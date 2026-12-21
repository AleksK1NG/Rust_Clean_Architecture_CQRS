//! Use an existing domain conversion for native rows.
mod common;

use pg_pool::{DbExecutorExt, driver::Row};

struct Item {
    id: i32,
}

impl TryFrom<&Row> for Item {
    type Error = anyhow::Error;

    fn try_from(row: &Row) -> Result<Self, Self::Error> {
        let id = row.try_get("id")?;
        anyhow::ensure!(id > 0, "invalid item id");

        Ok(Self { id })
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = common::pool().await?;

    let conn = pool.acquire().await?;

    let item = conn.query_one_as::<Item>("SELECT $1::integer AS id", &[&7_i32]).await?;

    anyhow::ensure!(item.id == 7);

    Ok(())
}
