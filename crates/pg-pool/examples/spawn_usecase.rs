//! Move an owned service handle into a task and keep the use case independent of Tokio spawning.
mod common;
#[path = "common/items.rs"]
mod items;
use pg_pool::DbPool;
use std::sync::Arc;

struct ItemService {
    pool: DbPool,
}

impl ItemService {
    /// Complete only a draft and return the committed label.
    async fn complete(&self, item_id: i32) -> anyhow::Result<String> {
        let mut conn = self.pool.get_conn().await?;
        items::setup(&conn).await?;

        let tx = self.pool.begin(&mut conn).await?;
        let query_handle = tx.as_conn();
        let complete_item_statement = query_handle
            .prepare_cached("UPDATE pg_temp.demo_items SET label = 'ready' WHERE id = $1 AND label = 'draft'")
            .await?;

        let updated_row_count = query_handle.execute(&complete_item_statement, &[&item_id]).await?;
        anyhow::ensure!(updated_row_count == 1, "expected one draft");

        tx.commit().await?;

        items::label(&conn, item_id).await
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let item_service = Arc::new(ItemService { pool: common::pool().await? });
    let task_item_service = Arc::clone(&item_service);

    let complete_item_task = tokio::spawn(async move { task_item_service.complete(1).await });

    let item_label = complete_item_task.await??;
    anyhow::ensure!(item_label == "ready");

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Use case returned {item_label}");
    }

    Ok(())
}
