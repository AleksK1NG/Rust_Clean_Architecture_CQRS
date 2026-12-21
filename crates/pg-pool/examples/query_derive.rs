//! Generate conversion for a simple projection with a renamed column and a nullable field.
mod common;

use pg_pool::{DbExecutorExt, PgRow};

#[derive(PgRow)]
struct Item {
    #[pg(rename = "item_id")]
    id: i32,
    label: Option<String>,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = common::pool().await?;

    let conn = pool.acquire().await?;

    let items = conn.query_as::<Item>("SELECT 7 AS item_id, NULL::text AS label", &[]).await?;

    anyhow::ensure!(matches!(items.as_slice(), [Item { id: 7, label: None }]));

    Ok(())
}
