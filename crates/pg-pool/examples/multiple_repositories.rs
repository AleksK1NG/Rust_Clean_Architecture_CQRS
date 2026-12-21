//! Share one transaction between inventory and reservation repositories.
mod common;
use pg_pool::DbTransaction;

struct Inventory;
struct Reservations;

impl Inventory {
    async fn take_one(&self, tx: &DbTransaction<'_>) -> anyhow::Result<()> {
        let query_handle = tx.as_conn();
        let decrement_stock_statement = query_handle
            .prepare_cached("UPDATE pg_temp.stock SET quantity = quantity - 1 WHERE id = 1 AND quantity > 0")
            .await?;

        let updated_row_count = query_handle.execute(&decrement_stock_statement, &[]).await?;
        anyhow::ensure!(updated_row_count == 1, "out of stock");

        Ok(())
    }
}

impl Reservations {
    async fn reserve(&self, tx: &DbTransaction<'_>) -> anyhow::Result<()> {
        tx.as_conn().batch_execute("INSERT INTO pg_temp.reservations VALUES (1)").await?;

        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;

    let tx = db_pool.begin(&mut conn).await?;
    tx.as_conn()
        .batch_execute(
            "CREATE TEMP TABLE stock(id INT PRIMARY KEY, quantity INT);
             INSERT INTO pg_temp.stock VALUES (1, 1);
             CREATE TEMP TABLE reservations(item_id INT REFERENCES pg_temp.stock)",
        )
        .await?;

    // The caller commits only after both repositories succeed.
    Inventory.take_one(&tx).await?;

    Reservations.reserve(&tx).await?;

    tx.commit().await?;

    let reservation_row = conn
        .query_one("SELECT quantity FROM pg_temp.stock JOIN pg_temp.reservations ON item_id = id", &[])
        .await?;
    anyhow::ensure!(reservation_row.try_get::<_, i32>(0)? == 0);

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("One reservation, zero remaining units");
    }

    Ok(())
}
