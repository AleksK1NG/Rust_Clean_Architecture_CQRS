use super::constants::{BROKER_FAILURE, COMMENT_AGGREGATE_TYPE, COMMENT_CREATED_EVENT, DELETE_EXPIRED_ERROR, PROCESSED_AFTER_RETRY_ERROR};
use super::queries::{CHECK_PROCESSED_SQL, EXPIRE_EVENT_SQL};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use orders_service::outbox::errors::OutboxError;
use orders_service::outbox::models::{NewOutboxEvent, OutboxEvent, OutboxEventId};
use orders_service::outbox::publisher_traits::OutboxPublisher;
use orders_service::outbox::relay::OutboxRelay;
use orders_service::outbox::repository::outbox_pg_repository::OutboxPgRepository;
use orders_service::outbox::repository::queries::{DELETE_OUTBOX_EVENTS_PROCESSED_BEFORE_SQL, LOCK_UNPROCESSED_OUTBOX_EVENTS_SQL};
use orders_service::outbox::repository_traits::OutboxRepository;
use pg_pool::{DbExecutorExt, DbPool, transaction_context};
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::fixtures::{PostgresFixture, app_config, eventually};

struct ControlledPublisher {
    available: Arc<AtomicBool>,
    attempts: mpsc::Sender<OutboxEventId>,
}

#[async_trait]
impl OutboxPublisher for ControlledPublisher {
    async fn publish_outbox_events(&self, outbox_events: &[OutboxEvent]) -> Result<(), OutboxError> {
        assert_eq!(outbox_events.len(), 1);
        if !self.available.load(Ordering::Acquire) {
            let _ = self.attempts.try_send(outbox_events[0].id);
            return Err(OutboxError::Internal(anyhow::anyhow!(BROKER_FAILURE)));
        }

        Ok(())
    }
}

#[tokio::test]
async fn relay_retries_failed_publication_and_cleans_up_only_expired_processed_events() {
    let postgres_fixture = PostgresFixture::migrated().await;
    let db_pool = postgres_fixture.pool().await;
    let outbox_repository = Arc::new(OutboxPgRepository::new(db_pool.clone()));

    let pending_event_id = write_event(&db_pool, &outbox_repository).await;

    let publisher_available = Arc::new(AtomicBool::new(false));
    let (attempt_sender, mut attempt_receiver) = mpsc::channel(1);

    let mut outbox_config = app_config().outbox;
    outbox_config.poll_interval_ms = 50;
    outbox_config.cleanup_interval_ms = 50;
    outbox_config.retention_hours = 24;
    outbox_config.cleanup_batch_size = 1;

    let outbox_relay = Arc::new(OutboxRelay::new(
        db_pool.clone(),
        outbox_repository.clone(),
        Arc::new(ControlledPublisher {
            available: publisher_available.clone(),
            attempts: attempt_sender,
        }),
        outbox_config,
    ));

    let shutdown_token = CancellationToken::new();
    let mut relay_tasks = JoinSet::new();

    relay_tasks.spawn({
        let outbox_relay = outbox_relay.clone();
        let shutdown_token = shutdown_token.clone();

        async move { outbox_relay.run_publishing(shutdown_token).await }
    });

    assert_eq!(
        tokio::time::timeout(Duration::from_secs(10), attempt_receiver.recv()).await.unwrap(),
        Some(pending_event_id)
    );
    assert_eq!(is_processed(&db_pool, pending_event_id).await, Some(false));

    publisher_available.store(true, Ordering::Release);

    eventually(PROCESSED_AFTER_RETRY_ERROR, || async {
        is_processed(&db_pool, pending_event_id).await == Some(true)
    })
    .await;

    shutdown_token.cancel();

    tokio::time::timeout(Duration::from_secs(5), relay_tasks.join_next()).await.unwrap().unwrap().unwrap();

    let expired_event_id = write_event(&db_pool, &outbox_repository).await;
    let unprocessed_event_id = write_event(&db_pool, &outbox_repository).await;

    let conn = db_pool.get_conn().await.unwrap();

    conn.execute(EXPIRE_EVENT_SQL, &[&expired_event_id.0]).await.unwrap();

    let cleanup_shutdown_token = CancellationToken::new();

    relay_tasks.spawn({
        let shutdown_token = cleanup_shutdown_token.clone();

        async move { outbox_relay.run_cleanup(shutdown_token).await }
    });

    eventually(DELETE_EXPIRED_ERROR, || async { is_processed(&db_pool, expired_event_id).await.is_none() }).await;

    assert_eq!(is_processed(&db_pool, pending_event_id).await, Some(true));
    assert_eq!(is_processed(&db_pool, unprocessed_event_id).await, Some(false));

    cleanup_shutdown_token.cancel();

    tokio::time::timeout(Duration::from_secs(5), relay_tasks.join_next()).await.unwrap().unwrap().unwrap();
}

#[transaction_context]
async fn write_event(db_pool: &DbPool, outbox_repository: &OutboxPgRepository) -> OutboxEventId {
    let outbox_event_id = OutboxEventId::new_v7();

    let tx = db_pool.start_transaction().await.unwrap();

    outbox_repository
        .create_outbox_event(&NewOutboxEvent {
            id: outbox_event_id,
            aggregate_type: COMMENT_AGGREGATE_TYPE,
            aggregate_id: Uuid::now_v7(),
            event_type: COMMENT_CREATED_EVENT,
            payload: json!({}),
        })
        .await
        .unwrap();

    tx.commit().await.unwrap();

    outbox_event_id
}

async fn is_processed(db_pool: &DbPool, outbox_event_id: OutboxEventId) -> Option<bool> {
    db_pool
        .get_conn()
        .await
        .unwrap()
        .query_opt(CHECK_PROCESSED_SQL, &[&outbox_event_id.0])
        .await
        .unwrap()
        .map(|processed_status_row| processed_status_row.get(0))
}

#[tokio::test]
async fn empty_publish_and_cleanup_batches_reuse_the_same_connection() {
    let mut postgres = PostgresFixture::migrated().await;
    postgres.config.max_connections = 1;

    let db_pool = postgres.pool().await;

    let original_pid: i32 = db_pool.executor().query_scalar("SELECT pg_backend_pid()", &[]).await.unwrap();

    let (attempts, _receiver) = mpsc::channel(1);

    let mut config = app_config().outbox;
    config.poll_interval_ms = 25;
    config.cleanup_interval_ms = 25;

    let relay = OutboxRelay::new(
        db_pool.clone(),
        Arc::new(OutboxPgRepository::new(db_pool.clone())),
        Arc::new(ControlledPublisher {
            available: Arc::new(AtomicBool::new(true)),
            attempts,
        }),
        config,
    );

    let shutdown = CancellationToken::new();

    let observe_batches = async {
        // The prepared statements and their execution counters belong to this PostgreSQL session.
        eventually("empty batches did not reuse the original session", || async {
            db_pool
                .executor()
                .exists(
                    "SELECT count(*) = 2 FROM pg_prepared_statements WHERE statement IN ($1, $2) AND generic_plans + custom_plans >= 2",
                    &[&LOCK_UNPROCESSED_OUTBOX_EVENTS_SQL, &DELETE_OUTBOX_EVENTS_PROCESSED_BEFORE_SQL],
                )
                .await
                .unwrap()
        })
        .await;

        shutdown.cancel();
    };

    tokio::join!(relay.run_publishing(shutdown.clone()), relay.run_cleanup(shutdown.clone()), observe_batches);

    let final_pid: i32 = db_pool.executor().query_scalar("SELECT pg_backend_pid()", &[]).await.unwrap();

    assert_eq!(original_pid, final_pid);
}
