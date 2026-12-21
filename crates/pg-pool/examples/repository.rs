//! Call a single repository through both supported execution modes.
mod common;
#[path = "common/items.rs"]
mod items;
use async_trait::async_trait;
use pg_pool::DbExecutor;
use std::sync::Arc;

#[async_trait]
trait ItemRepository: Send + Sync {
    async fn label(&self, db_executor: &dyn DbExecutor, item_id: i32) -> anyhow::Result<String>;
}

struct PgItems;

#[async_trait]
impl ItemRepository for PgItems {
    async fn label(&self, db_executor: &dyn DbExecutor, item_id: i32) -> anyhow::Result<String> {
        items::label(db_executor, item_id).await
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let item_repository: Arc<dyn ItemRepository> = Arc::new(PgItems);
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    // Read through the pooled object before taking its mutable borrow.
    let autocommit_label = item_repository.label(&conn, 1).await?;

    let tx = db_pool.begin(&mut conn).await?;
    let transaction_label = item_repository.label(&tx, 1).await?;

    tx.commit().await?;

    anyhow::ensure!(autocommit_label == transaction_label);

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Autocommit {autocommit_label}, transaction {transaction_label}");
    }

    Ok(())
}
