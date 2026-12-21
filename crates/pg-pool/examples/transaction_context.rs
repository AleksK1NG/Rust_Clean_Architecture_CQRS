//! One set of repository signatures for autocommit, manual, scoped and attributed transactions.
#[path = "common/inventory.rs"]
mod inventory;

use pg_pool::{DbExecutorExt, DbPool, transaction_context, transactional};

struct Inventory(DbPool);

impl Inventory {
    /// Plain reads also work before the transaction starts.
    async fn quantity(&self, item_id: i32) -> anyhow::Result<i32> {
        let quantity = self
            .0
            .executor()
            .query_scalar("SELECT quantity FROM pg_temp.stock WHERE item_id = $1", &[&item_id])
            .await?;

        Ok(quantity)
    }

    /// The stock update must participate in a transaction.
    async fn take_one(&self, item_id: i32) -> anyhow::Result<()> {
        let db = self.0.transaction_executor()?;

        let affected_rows = db.execute(inventory::TAKE_ONE, &[&item_id]).await?;
        anyhow::ensure!(affected_rows == 1, "out of stock");

        Ok(())
    }
}

struct Reservations(DbPool);

impl Reservations {
    /// Resolve the current transaction at query time.
    async fn reserve(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
        self.0.executor().execute(inventory::RESERVE, &[&reservation_id, &item_id]).await?;

        Ok(())
    }
}

struct Service {
    pool: DbPool,
    inventory: Inventory,
    reservations: Reservations,
}

impl Service {
    /// Install an empty context, then choose precisely where the transaction starts.
    #[transaction_context]
    async fn manual(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
        let quantity = self.inventory.quantity(item_id).await?;
        anyhow::ensure!(quantity > 0, "out of stock");

        let tx = self.pool.start_transaction().await?;

        self.inventory.take_one(item_id).await?;

        if let Err(error) = self.reservations.reserve(item_id, reservation_id).await {
            tx.rollback().await?;
            return Err(error);
        }

        tx.commit().await?;

        Ok(())
    }

    /// Limit the transaction to this block.
    async fn scoped(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
        self.pool
            .transaction_scope(async {
                self.inventory.take_one(item_id).await?;

                self.reservations.reserve(item_id, reservation_id).await
            })
            .await
    }

    /// Run the entire method in a contextual transaction.
    #[transactional(pool = self.pool)]
    async fn attributed(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
        self.inventory.take_one(item_id).await?;

        self.reservations.reserve(item_id, reservation_id).await
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let pool = inventory::pool().await?;
    let service = Service {
        inventory: Inventory(pool.clone()),
        reservations: Reservations(pool.clone()),
        pool,
    };

    inventory::demonstrate(&service.pool, "manual", async |item_id, reservation_id| {
        service.manual(item_id, reservation_id).await
    })
    .await?;

    inventory::demonstrate(&service.pool, "scope", async |item_id, reservation_id| {
        service.scoped(item_id, reservation_id).await
    })
    .await?;

    inventory::demonstrate(&service.pool, "attribute", async |item_id, reservation_id| {
        service.attributed(item_id, reservation_id).await
    })
    .await
}
