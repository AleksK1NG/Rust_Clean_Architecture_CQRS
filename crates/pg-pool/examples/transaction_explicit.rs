//! Commit manually. Early return drops the uncommitted transaction.
#[path = "common/inventory.rs"]
mod inventory;
#[path = "common/repositories.rs"]
mod repositories;

use pg_pool::DbPool;
use repositories::{Inventory, Reservations};

struct Service {
    pool: DbPool,
}

impl Service {
    /// Both writes must succeed together.
    async fn reserve(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
        let mut conn = self.pool.acquire().await?;

        let tx = conn.begin().await?;

        Inventory.take_one(&tx, item_id).await?;

        Reservations.reserve(&tx, item_id, reservation_id).await?;

        tx.commit().await?;

        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let service = Service {
        pool: inventory::pool().await?,
    };

    inventory::demonstrate(&service.pool, "explicit", async |item_id, reservation_id| {
        service.reserve(item_id, reservation_id).await
    })
    .await
}
