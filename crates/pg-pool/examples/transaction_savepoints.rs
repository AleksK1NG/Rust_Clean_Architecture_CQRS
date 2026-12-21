//! Discard an optional change, keep a second change and commit the outer transaction.
mod common;

use pg_pool::DbExecutorExt;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = common::pool().await?;

    let mut conn = pool.acquire().await?;

    let mut tx = conn.begin().await?;

    tx.execute("CREATE TEMP TABLE saved (id INT)", &[]).await?;

    let first = tx.savepoint().await?;

    first.execute("INSERT INTO pg_temp.saved VALUES (1)", &[]).await?;

    first.rollback().await?;

    let second = tx.savepoint().await?;

    second.execute("INSERT INTO pg_temp.saved VALUES (2)", &[]).await?;

    second.release().await?;

    tx.commit().await?;

    let saved_id: i32 = conn.query_scalar("SELECT id FROM pg_temp.saved", &[]).await?;
    anyhow::ensure!(saved_id == 2);

    Ok(())
}
