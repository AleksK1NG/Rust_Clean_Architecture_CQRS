//! Common Pool Operations: Transaction with `statement_timeout` and Ping.

use std::time::Duration;

use anyhow::Context;
use deadpool_postgres::{Object, Pool, Transaction};

use crate::errors::DbError;
use crate::{TransactionOptions, options::within, queries::PING_SQL};

/// Start a borrowed transaction and apply limits only to its session.
pub(crate) async fn begin_transaction(conn: &mut Object, pool_timeout: Duration, options: TransactionOptions) -> Result<Transaction<'_>, DbError> {
    within(options.deadline, async {
        let mut builder = conn.build_transaction().read_only(options.read_only);
        if let Some(isolation) = options.isolation {
            builder = builder.isolation_level(isolation);
        }

        let transaction = builder.start().await?;

        options.apply(transaction.client(), pool_timeout).await?;

        Ok(transaction)
    })
    .await
}

/// Verifies that the pool issues the connection and the server responds, no longer than `timeout`.
///
/// # Errors
///
/// There is no free connection, the server did not respond or responded with an error.
pub(crate) async fn ping_pool(db_pool: &Pool, timeout: Duration) -> anyhow::Result<()> {
    let ping_future = async {
        let conn = db_pool.get().await?;
        conn.execute(PING_SQL, &[]).await?;

        Ok::<(), DbError>(())
    };

    tokio::time::timeout(timeout, ping_future)
        .await
        .context("ping postgres: timed out")?
        .context("ping postgres")
}
