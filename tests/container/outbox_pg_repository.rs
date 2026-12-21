use super::constants::{CREATED_EVENT, EVENT_TEXT, ID_FIELD, ORDER_AGGREGATE_TYPE, SKIP_LOCKED_ERROR, TEXT_FIELD};
use super::queries::{AGGREGATE_ID_COLUMN, AGGREGATE_TYPE_COLUMN, EVENT_TYPE_COLUMN, FIND_EVENT_SQL, PAYLOAD_COLUMN, UNPROCESSED_COLUMN};
use std::sync::Arc;

use orders_service::orders::domain::OrderEventType;
use orders_service::outbox::models::{NewOutboxEvent, OutboxEventId};
use orders_service::outbox::repository::outbox_pg_repository::OutboxPgRepository;
use orders_service::outbox::repository_traits::OutboxRepository;
use pg_pool::{DbError, DbExecutorExt, DbPool, transaction_context};
use serde_json::json;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::fixtures::PostgresFixture;

/// Keep the isolated PostgreSQL server alive for the duration of the test.
struct TestDb {
    _postgres: PostgresFixture,
    db_pool: Arc<DbPool>,
    outbox_repository: OutboxPgRepository,
}

/// Read the stored envelope and processing state with the caller’s transaction visibility.
async fn find_outbox_event(db_pool: &DbPool, outbox_event_id: OutboxEventId) -> Option<(String, String, Uuid, serde_json::Value, bool)> {
    let outbox_row = db_pool.executor().query_opt(FIND_EVENT_SQL, &[&outbox_event_id.0]).await.unwrap()?;

    Some((
        outbox_row.get(AGGREGATE_TYPE_COLUMN),
        outbox_row.get(EVENT_TYPE_COLUMN),
        outbox_row.get(AGGREGATE_ID_COLUMN),
        outbox_row.get(PAYLOAD_COLUMN),
        outbox_row.get(UNPROCESSED_COLUMN),
    ))
}

/// Use a fresh database and the same pool for the repository and the worker.
async fn setup_test_db() -> TestDb {
    let postgres_fixture = PostgresFixture::migrated().await;
    let db_pool = postgres_fixture.pool().await;

    TestDb {
        _postgres: postgres_fixture,
        outbox_repository: OutboxPgRepository::new(db_pool.clone()),
        db_pool,
    }
}

/// Outbox event with an arbitrary aggregate.
fn new_outbox_event() -> NewOutboxEvent {
    let aggregate_id = Uuid::now_v7();

    NewOutboxEvent {
        id: OutboxEventId::new_v7(),
        aggregate_type: OrderEventType::AGGREGATE_TYPE,
        aggregate_id,
        event_type: OrderEventType::Created.as_str(),
        payload: json!({ (ID_FIELD): aggregate_id, (TEXT_FIELD): EVENT_TEXT }),
    }
}

#[transaction_context]
#[tokio::test]
async fn created_event_is_stored_unprocessed() {
    let test_database = setup_test_db().await;
    let outbox_event = new_outbox_event();

    let tx = test_database.db_pool.start_transaction().await.unwrap();

    test_database.outbox_repository.create_outbox_event(&outbox_event).await.unwrap();

    let stored_event = find_outbox_event(&test_database.db_pool, outbox_event.id).await;

    tx.rollback().await.unwrap();

    assert_eq!(
        stored_event,
        Some((
            ORDER_AGGREGATE_TYPE.to_owned(),
            CREATED_EVENT.to_owned(),
            outbox_event.aggregate_id,
            outbox_event.payload,
            true
        ))
    );
}

#[transaction_context]
#[tokio::test]
async fn event_without_commit_is_rolled_back() {
    let test_database = setup_test_db().await;
    let outbox_event = new_outbox_event();

    let tx = test_database.db_pool.start_transaction().await.unwrap();

    test_database.outbox_repository.create_outbox_event(&outbox_event).await.unwrap();

    drop(tx);

    assert_eq!(find_outbox_event(&test_database.db_pool, outbox_event.id).await, None);
}

#[transaction_context]
#[tokio::test]
async fn concurrent_workers_skip_locked_events_until_transaction_ends() {
    let test_database = setup_test_db().await;
    let outbox_repository = &test_database.outbox_repository;

    let first_event = new_outbox_event();
    let second_event = new_outbox_event();

    let tx = test_database.db_pool.start_transaction().await.unwrap();

    outbox_repository.create_outbox_event(&first_event).await.unwrap();

    outbox_repository.create_outbox_event(&second_event).await.unwrap();

    tx.commit().await.unwrap();

    let (locked, lock_acquired) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let worker_pool = test_database.db_pool.clone();

    let first_worker = tokio::spawn(pg_pool::context::scope(async move {
        let repository = OutboxPgRepository::new(worker_pool.clone());

        let tx = worker_pool.start_transaction().await.unwrap();

        let locked_events = repository.lock_unprocessed_outbox_events(1).await.unwrap();
        assert_eq!(locked_events[0].id, first_event.id);

        locked.send(()).unwrap();

        released.await.unwrap();

        tx.rollback().await.unwrap();
    }));

    lock_acquired.await.unwrap();

    let tx = test_database.db_pool.start_transaction().await.unwrap();

    let second_worker_events = tokio::time::timeout(std::time::Duration::from_secs(2), outbox_repository.lock_unprocessed_outbox_events(10))
        .await
        .expect(SKIP_LOCKED_ERROR)
        .unwrap();

    assert_eq!(second_worker_events.iter().map(|event| event.id).collect::<Vec<_>>(), [second_event.id]);

    outbox_repository.mark_outbox_events_processed_by_ids(&[second_event.id]).await.unwrap();

    tx.commit().await.unwrap();

    release.send(()).unwrap();

    first_worker.await.unwrap();

    let tx = test_database.db_pool.start_transaction().await.unwrap();

    let available_events = outbox_repository.lock_unprocessed_outbox_events(10).await.unwrap();

    tx.rollback().await.unwrap();

    assert_eq!(available_events.iter().map(|event| event.id).collect::<Vec<_>>(), [first_event.id]);
}

#[tokio::test]
async fn outbox_requires_a_transaction_and_sql_errors_discard_all_writes() {
    let test_database = setup_test_db().await;
    let repository = &test_database.outbox_repository;
    let event = new_outbox_event();

    let outside_error = repository.create_outbox_event(&event).await.unwrap_err();

    let orders_service::outbox::errors::OutboxError::Internal(cause) = outside_error;
    assert!(matches!(cause.downcast_ref::<DbError>(), Some(DbError::TransactionRequired)));

    pg_pool::context::scope(async {
        let tx = test_database.db_pool.start_transaction().await.unwrap();

        repository.create_outbox_event(&event).await.unwrap();

        let duplicate = repository.create_outbox_event(&event).await;

        assert!(duplicate.is_err());
        assert!(matches!(tx.commit().await, Err(DbError::RollbackRequired)));
    })
    .await;

    assert_eq!(find_outbox_event(&test_database.db_pool, event.id).await, None);
}

#[tokio::test]
async fn installing_a_context_does_not_check_out_a_connection() {
    let postgres = PostgresFixture::migrated().await;
    let db_pool = postgres.pool().await;

    let available_before = db_pool.pool_status().available;
    assert_eq!(available_before, 1);

    check_context_entry(&db_pool, available_before).await;

    assert_eq!(db_pool.pool_status().available, available_before);
}

#[transaction_context]
async fn check_context_entry(db_pool: &DbPool, available_before: usize) {
    assert_eq!(db_pool.pool_status().available, available_before);
    assert!(matches!(db_pool.transaction_executor(), Err(DbError::TransactionRequired)));

    let tx = db_pool.start_transaction().await.unwrap();

    assert_eq!(db_pool.pool_status().available, 0);

    tx.rollback().await.unwrap();
}
