//! Opt-in tests for an isolated, direct PostgreSQL endpoint.
#![cfg(all(feature = "transaction-context", feature = "macros"))]

#[path = "../examples/common/config.rs"]
mod config;
use std::time::Duration;

use pg_pool::{DbError, DbExecutor, DbExecutorExt, DbPool, DbPools, DbPoolsConfig, IsolationLevel, PgRow, TransactionOptions, context, transactional};
use tokio::{sync::oneshot, time::Instant};

async fn pool() -> anyhow::Result<DbPool> {
    DbPool::connect(&config::config()?, "pg-pool-tests").await
}

#[derive(PgRow, Debug, PartialEq)]
struct Item {
    #[pg(rename = "item_id")]
    id: i32,
    label: Option<String>,
}

#[transactional(pool = pool, tx = tx, isolation = RepeatableRead, read_only = true)]
async fn read_item(pool: &DbPool) -> Result<Item, DbError> {
    assert_eq!(tx.query_scalar::<String>("SHOW transaction_read_only", &[]).await?, "on");
    assert_eq!(tx.query_scalar::<String>("SHOW transaction_isolation", &[]).await?, "repeatable read");

    tx.query_one_as("SELECT 17 AS item_id, NULL::text AS label", &[]).await
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL server"]
async fn mapped_and_native_results_agree_and_invalid_rows_report_decode() -> anyhow::Result<()> {
    let pool = pool().await?;
    let conn = pool.acquire().await?;
    let db: &dyn DbExecutor = &conn;
    let sql = "SELECT 17 AS item_id, NULL::text AS label";

    let native_row = db.query_one(sql, &[]).await?;
    let mapped = read_item(&pool).await?;

    assert_eq!(Item::try_from(&native_row)?, mapped);
    assert_eq!(db.query_as::<Item>(sql, &[]).await?, vec![mapped]);
    assert_eq!(db.query_opt_as::<Item>("SELECT 1 WHERE FALSE", &[]).await?, None);
    assert!(matches!(db.query_one_as::<Item>("SELECT 'bad' AS item_id", &[]).await, Err(DbError::Decode(_))));

    Ok(())
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL server"]
async fn autocommit_and_manual_guards_never_reuse_a_transaction() -> anyhow::Result<()> {
    let pool = pool().await?;
    let other_pool = DbPool::connect(&config::config()?, "other-pool").await?;

    assert!(matches!(pool.start_transaction().await, Err(DbError::TransactionContextMissing)));
    assert!(matches!(pool.transaction_executor(), Err(DbError::TransactionRequired)));
    assert!(pool.executor().exists("SELECT true", &[]).await?);

    context::scope(async {
        let tx = pool.start_transaction().await?;
        let strict = pool.transaction_executor()?;
        let automatic = pool.executor();

        assert!(matches!(pool.start_transaction().await, Err(DbError::TransactionAlreadyActive)));
        assert!(matches!(
            other_pool.executor().query_one("SELECT 1", &[]).await,
            Err(DbError::TransactionPoolMismatch)
        ));

        let first = strict.query_scalar::<i64>("SELECT txid_current()", &[]).await?;
        let second = automatic.query_scalar::<i64>("SELECT txid_current()", &[]).await?;

        assert_eq!(first, second);

        tx.commit().await?;

        assert!(matches!(strict.query_one("SELECT 1", &[]).await, Err(DbError::TransactionClosed)));
        assert!(matches!(automatic.query_one("SELECT 1", &[]).await, Err(DbError::TransactionClosed)));

        let next = pool.start_transaction().await?;

        assert!(matches!(strict.query_one("SELECT 1", &[]).await, Err(DbError::TransactionClosed)));

        next.rollback().await?;

        Ok::<(), DbError>(())
    })
    .await?;

    Ok(())
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL server"]
async fn cancelling_a_task_discards_uncommitted_writes_and_releases_the_checkout() -> anyhow::Result<()> {
    let mut settings = config::config()?;
    settings.max_connections = 1;

    let pool = DbPool::connect(&settings, "cancel-test").await?;
    let table = format!("public.pg_pool_cancel_{}", std::process::id());

    pool.executor().execute(&format!("CREATE TABLE {table} (id INT PRIMARY KEY)"), &[]).await?;

    for contextual in [false, true] {
        let (written, observed) = oneshot::channel();
        let writer = pool.clone();
        let insert = format!("INSERT INTO {table} VALUES (1)");

        let task = tokio::spawn(async move {
            if contextual {
                writer
                    .transaction_scope(async {
                        writer.executor().execute(&insert, &[]).await?;

                        written.send(()).unwrap();

                        std::future::pending::<Result<(), DbError>>().await
                    })
                    .await
            } else {
                writer
                    .in_transaction(async move |tx| {
                        tx.execute(&insert, &[]).await?;

                        written.send(()).unwrap();

                        std::future::pending::<Result<(), DbError>>().await
                    })
                    .await
            }
        });

        tokio::time::timeout(Duration::from_secs(5), observed).await??;

        task.abort();

        assert!(task.await.unwrap_err().is_cancelled());

        let rows: i64 = pool.executor().query_scalar(&format!("SELECT count(*) FROM {table}"), &[]).await?;

        assert_eq!(rows, 0);
        assert_eq!(pool.pool_status().available, 1);
    }

    pool.executor().execute(&format!("DROP TABLE {table}"), &[]).await?;

    Ok(())
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL server"]
async fn concurrent_scopes_are_isolated_and_spawn_does_not_inherit_the_transaction() -> anyhow::Result<()> {
    let pool = pool().await?;
    let both_open = tokio::sync::Barrier::new(2);

    let operation = async || {
        pool.transaction_scope(async {
            let tx_id = pool.transaction_executor()?.query_scalar::<i64>("SELECT txid_current()", &[]).await?;

            both_open.wait().await;

            let child_pool = pool.clone();
            let child = tokio::spawn(async move {
                assert!(matches!(child_pool.transaction_executor(), Err(DbError::TransactionRequired)));

                child_pool.executor().query_scalar::<i64>("SELECT txid_current()", &[]).await
            });

            assert_ne!(child.await??, tx_id);

            Ok::<_, anyhow::Error>(tx_id)
        })
        .await
    };

    let (first, second) = tokio::time::timeout(Duration::from_secs(5), async { tokio::try_join!(operation(), operation()) }).await??;

    assert_ne!(first, second);

    Ok(())
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL server"]
async fn aborted_query_prevents_commit_and_overlap_is_rejected() -> anyhow::Result<()> {
    let pool = pool().await?;

    context::scope(async {
        let tx = pool.start_transaction().await?;
        let executor = pool.executor();

        {
            let pending = executor.query_one("SELECT pg_sleep(0.25)", &[]);
            tokio::pin!(pending);

            tokio::select! {
                biased;

                _ = &mut pending => panic!("query completed before the other branch could run"),
                overlapping = executor.query_one("SELECT 1", &[]) => {
                    assert!(matches!(overlapping, Err(DbError::TransactionBusy)));
                }
            }
        }

        assert!(matches!(executor.query_one("SELECT 1", &[]).await, Err(DbError::RollbackRequired)));
        assert!(matches!(tx.commit().await, Err(DbError::RollbackRequired)));

        Ok::<_, DbError>(())
    })
    .await?;

    Ok(())
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL server"]
async fn options_apply_locally_and_expired_operations_do_not_start() -> anyhow::Result<()> {
    let pool = pool().await?;
    let expired = TransactionOptions::new().deadline(Instant::now());

    let stopped: Result<(), DbError> = pool.in_transaction_with(expired, async |_| panic!("expired body ran")).await;

    assert!(matches!(stopped, Err(DbError::DeadlineExceeded)));

    let options = TransactionOptions::new()
        .isolation(IsolationLevel::Serializable)
        .read_only(true)
        .statement_timeout(Duration::from_millis(2234))
        .lock_timeout(Duration::from_millis(111));

    pool.transaction_scope_with(options, async {
        let db = pool.executor();

        assert_eq!(db.query_scalar::<String>("SHOW transaction_isolation", &[]).await?, "serializable");
        assert_eq!(db.query_scalar::<String>("SHOW transaction_read_only", &[]).await?, "on");
        assert_eq!(db.query_scalar::<String>("SHOW statement_timeout", &[]).await?, "2234ms");
        assert_eq!(db.query_scalar::<String>("SHOW lock_timeout", &[]).await?, "111ms");

        Ok::<_, DbError>(())
    })
    .await?;

    assert_eq!(pool.executor().query_scalar::<String>("SHOW lock_timeout", &[]).await?, "0");

    Ok(())
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL server"]
async fn writer_overrides_session_default_and_savepoint_discards_only_its_changes() -> anyhow::Result<()> {
    let settings = config::config()?;
    let pools = DbPools::new(
        &DbPoolsConfig {
            write: settings.clone(),
            read: settings,
        },
        "split-pools",
    )?;

    let mut legacy = pools.get_write_conn().await?;

    legacy.batch_execute("SET default_transaction_read_only TO on").await?;

    let tx = pools.begin_write(&mut legacy).await?;

    assert_eq!(tx.query_scalar::<String>("SHOW transaction_read_only", &[]).await?, "off");

    tx.rollback().await?;

    let mut conn = pools.writer().acquire().await?;

    let mut tx = conn.begin().await?;

    tx.execute("CREATE TEMP TABLE saved (id INTEGER)", &[]).await?;

    tx.execute("INSERT INTO saved VALUES (1)", &[]).await?;

    let savepoint = tx.savepoint().await?;

    savepoint.execute("INSERT INTO saved VALUES (2)", &[]).await?;

    savepoint.rollback().await?;

    assert_eq!(tx.query_scalar::<i64>("SELECT count(*) FROM saved", &[]).await?, 1);

    tx.commit().await?;

    Ok(())
}
