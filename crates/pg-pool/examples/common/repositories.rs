//! Both repositories use the same transaction, owned by the use case.
use crate::inventory::{RESERVE, TAKE_ONE};
use pg_pool::{DbExecutorExt, DbTransaction};

pub struct Inventory;

impl Inventory {
    /// Reserve stock only when a unit remains.
    pub async fn take_one(&self, tx: &DbTransaction<'_>, item_id: i32) -> anyhow::Result<()> {
        let affected_rows = tx.execute(TAKE_ONE, &[&item_id]).await?;
        anyhow::ensure!(affected_rows == 1, "out of stock");

        Ok(())
    }
}

pub struct Reservations;

impl Reservations {
    /// The table rejects nonpositive reservation IDs.
    pub async fn reserve(&self, tx: &DbTransaction<'_>, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
        tx.execute(RESERVE, &[&reservation_id, &item_id]).await?;

        Ok(())
    }
}
