use super::constants::{COPY_ROWS, DEFAULT_STATEMENT_TIMEOUT, INVALID_INTEGER, LOCAL_STATEMENT_TIMEOUT, READ_ONLY_OFF, TEST_APPLICATION_NAME};
use super::queries::{
    COPY_IN_SQL, COPY_OUT_SQL, CREATE_BATCH_TABLE_SQL, ENABLE_READ_ONLY_SQL, INSERT_BATCH_ROW_SQL, INSERT_BATCH_ROWS_SQL, READ_ONLY_SETTING_SQL,
    SELECT_BATCH_ROWS_SQL, SET_DATABASE_READ_ONLY_SQL, STATEMENT_TIMEOUT_SQL,
};
use std::time::Duration;

use pg_pool::{DBTxConn, DbPool};

use super::fixtures::PostgresFixture;

#[tokio::test]
async fn begin_opens_a_writable_transaction_with_a_local_statement_timeout() {
    let mut postgres_fixture = PostgresFixture::start().await;
    postgres_fixture.config.statement_timeout_ms = 1234;
    let db_pool = postgres_fixture.pool().await;
    let mut connection = db_pool.get_conn().await.unwrap();

    connection.batch_execute(ENABLE_READ_ONLY_SQL).await.unwrap();

    let tx = db_pool.begin(&mut connection).await.unwrap();
    let transaction_handle = tx.as_conn();
    let read_only_statement = transaction_handle.prepare_cached(READ_ONLY_SETTING_SQL).await.unwrap();
    let read_only_setting: String = transaction_handle.query_one(&read_only_statement, &[]).await.unwrap().get(0);

    assert_eq!(read_only_setting, READ_ONLY_OFF);

    let timeout_statement = transaction_handle.prepare_cached(STATEMENT_TIMEOUT_SQL).await.unwrap();
    let statement_timeout: String = transaction_handle.query_one(&timeout_statement, &[]).await.unwrap().get(0);

    assert_eq!(statement_timeout, LOCAL_STATEMENT_TIMEOUT);

    tx.rollback().await.unwrap();

    let session_statement_timeout: String = connection.query_one(STATEMENT_TIMEOUT_SQL, &[]).await.unwrap().get(0);

    assert_eq!(session_statement_timeout, DEFAULT_STATEMENT_TIMEOUT);
}

#[tokio::test]
async fn writable_check_rejects_a_read_only_database() {
    let postgres_fixture = PostgresFixture::start().await;
    let db_pool = postgres_fixture.pool().await;

    db_pool.check_writable(Duration::from_secs(2)).await.unwrap();
    let connection = db_pool.get_conn().await.unwrap();
    connection.batch_execute(SET_DATABASE_READ_ONLY_SQL).await.unwrap();

    let read_only_pool = DbPool::connect(&postgres_fixture.config, TEST_APPLICATION_NAME).await.unwrap();

    assert!(read_only_pool.check_writable(Duration::from_secs(2)).await.is_err());
}

#[tokio::test]
async fn batch_and_copy_preserve_transaction_boundaries() {
    let postgres_fixture = PostgresFixture::start().await;
    let db_pool = postgres_fixture.pool().await;

    let mut connection = db_pool.get_conn().await.unwrap();
    DBTxConn::from(&connection).batch_execute(CREATE_BATCH_TABLE_SQL).await.unwrap();

    let mut tx = db_pool.begin(&mut connection).await.unwrap();

    assert_eq!(tx.execute_batch(INSERT_BATCH_ROW_SQL, &[]).await.unwrap(), 0);
    assert_eq!(tx.execute_batch(INSERT_BATCH_ROW_SQL, &[&[&1_i32], &[&2_i32]]).await.unwrap(), 2);

    // A client-side bind error may leave the server transaction open.

    assert!(tx.execute_batch(INSERT_BATCH_ROW_SQL, &[&[&3_i32], &[&INVALID_INTEGER]]).await.is_err());

    tx.rollback().await.unwrap();

    let mut tx = db_pool.begin(&mut connection).await.unwrap();

    assert!(tx.execute_batch(INSERT_BATCH_ROW_SQL, &[&[&3_i32], &[&3_i32]]).await.is_err());

    tx.rollback().await.unwrap();

    let tx = db_pool.begin(&mut connection).await.unwrap();
    let upsert_statement = tx.as_conn().prepare_cached(INSERT_BATCH_ROWS_SQL).await.unwrap();
    let inserted_rows = tx.as_conn().query(&upsert_statement, &[&vec![1_i32, 2_i32]]).await.unwrap();

    assert_eq!(inserted_rows.len(), 2);

    tx.rollback().await.unwrap();

    let tx = db_pool.begin(&mut connection).await.unwrap();
    let copy_sink = tx.as_conn().copy_in(COPY_IN_SQL).await.unwrap();
    let mut copy_sink = std::pin::pin!(copy_sink);
    futures_util::SinkExt::send(&mut copy_sink, bytes::Bytes::from_static(COPY_ROWS)).await.unwrap();

    assert_eq!(copy_sink.finish().await.unwrap(), 2);

    tx.commit().await.unwrap();

    let query_handle = DBTxConn::from(&connection);
    let select_rows_statement = query_handle.prepare_cached(SELECT_BATCH_ROWS_SQL).await.unwrap();
    let row_stream = query_handle.query_raw(&select_rows_statement, &[]).await.unwrap();
    let mut row_stream = std::pin::pin!(row_stream);
    use futures_util::TryStreamExt;

    assert_eq!(row_stream.try_next().await.unwrap().unwrap().get::<_, i32>(0), 4);
    assert_eq!(row_stream.try_next().await.unwrap().unwrap().get::<_, i32>(0), 5);
    assert!(row_stream.try_next().await.unwrap().is_none());

    let copy_output_stream = query_handle.copy_out(COPY_OUT_SQL).await.unwrap();
    let exported_chunks: Vec<bytes::Bytes> = copy_output_stream.try_collect().await.unwrap();

    assert_eq!(exported_chunks.concat(), COPY_ROWS);
}
