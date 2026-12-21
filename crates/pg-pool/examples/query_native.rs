//! Read the driver's native PostgreSQL Row.
mod common;

use pg_pool::DbExecutorExt;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = common::pool().await?;

    let conn = pool.acquire().await?;

    let row = conn.query_one("SELECT $1::integer AS id", &[&7_i32]).await?;

    anyhow::ensure!(row.try_get::<_, i32>("id")? == 7);

    Ok(())
}
