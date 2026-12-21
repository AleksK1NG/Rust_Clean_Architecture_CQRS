//! The attribute passes tx to the body and uses the same manager as in_transaction.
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
    #[pg_pool::transactional(pool = self.pool, tx = tx)]
    async fn reserve(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
        Inventory.take_one(tx, item_id).await?;

        Reservations.reserve(tx, item_id, reservation_id).await
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let service = Service {
        pool: inventory::pool().await?,
    };

    inventory::demonstrate(&service.pool, "macro", async |item_id, reservation_id| {
        service.reserve(item_id, reservation_id).await
    })
    .await
}
