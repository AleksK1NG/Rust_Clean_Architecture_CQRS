//! Confirm that PostgreSQL rejects writes during read-only work.
mod common;

use pg_pool::{DbExecutorExt, driver::error::SqlState};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = common::pool().await?;

    let mut conn = pool.acquire().await?;

    let tx = conn.begin_read_only().await?;

    let is_read_only = tx.query_scalar::<String>("SHOW transaction_read_only", &[]).await?;
    anyhow::ensure!(is_read_only == "on");

    let write = tx.execute("CREATE TABLE example_read_only_probe (id INT)", &[]).await;

    tx.rollback().await?;

    anyhow::ensure!(matches!(write, Err(error) if error.sql_state() == Some(&SqlState::READ_ONLY_SQL_TRANSACTION)));

    Ok(())
}
