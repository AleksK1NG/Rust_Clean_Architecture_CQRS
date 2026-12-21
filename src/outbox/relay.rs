//! Concurrent relays can publish snapshots out of order. The search projection checks the order version.

use super::constants::{
    BEGIN_TRANSACTION_ERROR, COMMIT_TRANSACTION_ERROR, DELETE_PROCESSED_ERROR, LOCK_EVENTS_ERROR, MARK_PROCESSED_ERROR, PUBLISH_BATCH_TIMEOUT_ERROR,
    PUBLISH_EVENTS_ERROR, ROLLBACK_EMPTY_BATCH_ERROR, ROLLBACK_EMPTY_CLEANUP_BATCH_ERROR, ROLLBACK_UNPUBLISHED_BATCH_ERROR,
};
use std::sync::Arc;

use anyhow::anyhow;
use chrono::{DateTime, TimeDelta, Utc};
use pg_pool::{DbPool, transaction_context};
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;

use crate::config::OutboxConfig;
use crate::infra::observability::SpanErrExt;
use crate::outbox::errors::OutboxError;
use crate::outbox::models::OutboxEventId;
use crate::outbox::publisher_traits::OutboxPublisher;
use crate::outbox::repository_traits::OutboxRepository;

/// Publishes pending events using the same pool as order commands.
pub struct OutboxRelay {
    db_pool: Arc<DbPool>,
    outbox_repository: Arc<dyn OutboxRepository>,
    outbox_publisher: Arc<dyn OutboxPublisher>,
    outbox_config: OutboxConfig,
}

impl OutboxRelay {
    /// Creates a relay with separate publishing and cleanup schedules.
    pub fn new(
        db_pool: Arc<DbPool>,
        outbox_repository: Arc<dyn OutboxRepository>,
        outbox_publisher: Arc<dyn OutboxPublisher>,
        outbox_config: OutboxConfig,
    ) -> Self {
        Self {
            db_pool,
            outbox_repository,
            outbox_publisher,
            outbox_config,
        }
    }

    /// Drain full batches immediately. Retry uncommitted events on the next poll.
    pub async fn run_publishing(&self, shutdown_token: CancellationToken) {
        let batch_size = self.outbox_config.batch_size as usize;
        let mut poll_interval = tokio::time::interval(self.outbox_config.poll_interval());
        poll_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                biased;

                () = shutdown_token.cancelled() => break,
                _ = poll_interval.tick() => {}
            }

            while !shutdown_token.is_cancelled() {
                match self.publish_batch().await {
                    Ok(published_count) if published_count == batch_size => {}
                    // Incomplete batch or error: wait for the next tick.
                    Ok(_) | Err(_) => break,
                }
            }
        }

        tracing::info!("outbox publishing stopped");
    }

    /// Periodically delete processed events older than the retention period.
    pub async fn run_cleanup(&self, shutdown_token: CancellationToken) {
        let mut cleanup_interval = tokio::time::interval(self.outbox_config.cleanup_interval());
        cleanup_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                biased;

                () = shutdown_token.cancelled() => break,
                _ = cleanup_interval.tick() => {}
            }

            // Report cleanup only when a successful pass removed events.
            if let Ok(deleted_count) = self.delete_processed_events(&shutdown_token).await
                && deleted_count > 0
            {
                tracing::info!(deleted_count, "processed outbox events deleted");
            }
        }

        tracing::info!("outbox cleanup stopped");
    }

    /// Publishes one batch in a transaction: lock → publish → mark processed → commit.
    /// If commit is not acknowledged, publication may be repeated.
    #[tracing::instrument(name = "OutboxRelay.publish_batch", skip_all, fields(published_count = tracing::field::Empty))]
    #[transaction_context]
    async fn publish_batch(&self) -> Result<usize, OutboxError> {
        let tx = self.db_pool.start_transaction().await.log_span_err(BEGIN_TRANSACTION_ERROR)?;

        let outbox_events = self
            .outbox_repository
            .lock_unprocessed_outbox_events(self.outbox_config.batch_size)
            .await
            .record_span_err(LOCK_EVENTS_ERROR)?;

        if outbox_events.is_empty() {
            tx.rollback().await.log_span_err(ROLLBACK_EMPTY_BATCH_ERROR)?;

            return Ok(0);
        }

        let publish_timeout = self.outbox_config.publish_timeout();

        let publication = tokio::time::timeout(publish_timeout, self.outbox_publisher.publish_outbox_events(&outbox_events))
            .await
            .map_err(|_| {
                tracing::error!(
                    timeout_ms = publish_timeout.as_millis(),
                    count = outbox_events.len(),
                    "outbox batch publish timed out"
                );
                OutboxError::Internal(anyhow!(PUBLISH_BATCH_TIMEOUT_ERROR))
            })
            .and_then(|publication| publication.record_span_err(PUBLISH_EVENTS_ERROR));
        if let Err(error) = publication {
            tx.rollback().await.log_span_err(ROLLBACK_UNPUBLISHED_BATCH_ERROR)?;

            return Err(error);
        }

        let outbox_event_ids: Vec<OutboxEventId> = outbox_events.iter().map(|outbox_event| outbox_event.id).collect();

        self.outbox_repository
            .mark_outbox_events_processed_by_ids(&outbox_event_ids)
            .await
            .record_span_err(MARK_PROCESSED_ERROR)?;

        tx.commit().await.log_span_err(COMMIT_TRANSACTION_ERROR)?;

        tracing::Span::current().record("published_count", outbox_events.len());

        Ok(outbox_events.len())
    }

    /// Commit each cleanup batch separately. Stop on cancellation or a partial batch.
    #[tracing::instrument(name = "OutboxRelay.delete_processed_events", skip_all, fields(deleted_count = tracing::field::Empty))]
    async fn delete_processed_events(&self, shutdown_token: &CancellationToken) -> Result<u64, OutboxError> {
        // Skip deletion if the retention cutoff cannot be represented.
        let processed_before = TimeDelta::from_std(self.outbox_config.retention())
            .ok()
            .and_then(|retention| Utc::now().checked_sub_signed(retention))
            .unwrap_or(DateTime::<Utc>::MIN_UTC);
        let cleanup_batch_size = self.outbox_config.cleanup_batch_size;

        let mut deleted_count = 0;
        while !shutdown_token.is_cancelled() {
            let batch_deleted_count = self.delete_processed_batch(processed_before).await?;

            deleted_count += batch_deleted_count;

            if batch_deleted_count < u64::from(cleanup_batch_size) {
                break;
            }
        }

        tracing::Span::current().record("deleted_count", deleted_count);

        Ok(deleted_count)
    }

    #[transaction_context]
    async fn delete_processed_batch(&self, processed_before: DateTime<Utc>) -> Result<u64, OutboxError> {
        let tx = self.db_pool.start_transaction().await.log_span_err(BEGIN_TRANSACTION_ERROR)?;

        let deleted_count = self
            .outbox_repository
            .delete_outbox_events_processed_before(processed_before, self.outbox_config.cleanup_batch_size)
            .await
            .record_span_err(DELETE_PROCESSED_ERROR)?;

        if deleted_count == 0 {
            tx.rollback().await.log_span_err(ROLLBACK_EMPTY_CLEANUP_BATCH_ERROR)?;
        } else {
            tx.commit().await.log_span_err(COMMIT_TRANSACTION_ERROR)?;
        }

        Ok(deleted_count)
    }
}
