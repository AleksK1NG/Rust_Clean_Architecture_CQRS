//! PostgreSQL implementation of [`OutboxRepository`] using the caller’s session.

use super::constants::{INSERT_EVENT_ERROR, MAP_EVENT_ERROR};
use crate::outbox::constants::{DELETE_PROCESSED_ERROR, LOCK_EVENTS_ERROR, MARK_PROCESSED_ERROR};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pg_pool::{DbExecutorExt, DbPool};
use std::sync::Arc;
use tokio_postgres::types::Json;
use uuid::Uuid;

use crate::infra::observability::current_trace_context;
use crate::outbox::errors::OutboxError;
use crate::outbox::models::{NewOutboxEvent, OutboxEvent, OutboxEventId};
use crate::outbox::repository::queries::{
    DELETE_OUTBOX_EVENTS_PROCESSED_BEFORE_SQL, INSERT_OUTBOX_EVENT_SQL, LOCK_UNPROCESSED_OUTBOX_EVENTS_SQL, MARK_OUTBOX_EVENTS_PROCESSED_BY_IDS_SQL,
};
use crate::outbox::repository::utils::database_error;
use crate::outbox::repository_traits::OutboxRepository;

/// Outbox repository in Postgres.
pub struct OutboxPgRepository {
    db_pool: Arc<DbPool>,
}

impl OutboxPgRepository {
    pub fn new(db_pool: Arc<DbPool>) -> Self {
        Self { db_pool }
    }
}

#[async_trait]
impl OutboxRepository for OutboxPgRepository {
    #[tracing::instrument(
        name = "OutboxRepository.create_outbox_event",
        skip_all,
        fields(event_id = %new_outbox_event.id, event_type = new_outbox_event.event_type, aggregate_id = %new_outbox_event.aggregate_id)
    )]
    async fn create_outbox_event(&self, new_outbox_event: &NewOutboxEvent) -> Result<(), OutboxError> {
        let executor = self.db_pool.transaction_executor()?;

        let trace_context = Json(current_trace_context());

        executor
            .execute(
                INSERT_OUTBOX_EVENT_SQL,
                &[
                    &new_outbox_event.id.0,
                    &new_outbox_event.aggregate_type,
                    &new_outbox_event.aggregate_id,
                    &new_outbox_event.event_type,
                    &new_outbox_event.payload,
                    &trace_context,
                ],
            )
            .await
            .map_err(|error| database_error(INSERT_EVENT_ERROR, error))?;

        Ok(())
    }

    #[tracing::instrument(name = "OutboxRepository.lock_unprocessed_outbox_events", skip_all, fields(limit = batch_limit, locked_count = tracing::field::Empty))]
    async fn lock_unprocessed_outbox_events(&self, batch_limit: u32) -> Result<Vec<OutboxEvent>, OutboxError> {
        let executor = self.db_pool.transaction_executor()?;

        let outbox_rows = executor
            .query(LOCK_UNPROCESSED_OUTBOX_EVENTS_SQL, &[&i64::from(batch_limit)])
            .await
            .map_err(|error| database_error(LOCK_EVENTS_ERROR, error))?;
        tracing::Span::current().record("locked_count", outbox_rows.len());

        outbox_rows
            .iter()
            .map(OutboxEvent::try_from)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| database_error(MAP_EVENT_ERROR, error))
    }

    #[tracing::instrument(name = "OutboxRepository.mark_outbox_events_processed_by_ids", skip_all, fields(count = outbox_event_ids.len()))]
    async fn mark_outbox_events_processed_by_ids(&self, outbox_event_ids: &[OutboxEventId]) -> Result<(), OutboxError> {
        let executor = self.db_pool.transaction_executor()?;

        let event_uuids: Vec<Uuid> = outbox_event_ids.iter().map(|outbox_event_id| outbox_event_id.0).collect();

        executor
            .execute(MARK_OUTBOX_EVENTS_PROCESSED_BY_IDS_SQL, &[&event_uuids])
            .await
            .map_err(|error| database_error(MARK_PROCESSED_ERROR, error))?;

        Ok(())
    }

    #[tracing::instrument(name = "OutboxRepository.delete_outbox_events_processed_before", skip_all, fields(%processed_before, limit = batch_limit))]
    async fn delete_outbox_events_processed_before(&self, processed_before: DateTime<Utc>, batch_limit: u32) -> Result<u64, OutboxError> {
        let executor = self.db_pool.transaction_executor()?;

        executor
            .execute(DELETE_OUTBOX_EVENTS_PROCESSED_BEFORE_SQL, &[&processed_before, &i64::from(batch_limit)])
            .await
            .map_err(|error| database_error(DELETE_PROCESSED_ERROR, error))
    }
}
