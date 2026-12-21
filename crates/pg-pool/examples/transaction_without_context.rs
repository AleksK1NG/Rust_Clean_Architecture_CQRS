//! A standalone query checks out a connection. A strict operation fails before SQL.
mod common;

use pg_pool::{DbError, DbExecutorExt};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = common::pool().await?;

    let answer: i32 = pool.executor().query_scalar("SELECT 42", &[]).await?;

    anyhow::ensure!(answer == 42);
    anyhow::ensure!(matches!(pool.transaction_executor(), Err(DbError::TransactionRequired)));

    Ok(())
}
