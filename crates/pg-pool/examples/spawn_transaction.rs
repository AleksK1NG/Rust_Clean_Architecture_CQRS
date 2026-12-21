//! Keep the checkout, transaction and commit inside the spawned task.
mod common;
#[path = "common/items.rs"]
mod items;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;

    // The task owns the pool handle. No borrowed connection crosses spawn.
    let update_item_task = tokio::spawn(async move {
        let mut conn = db_pool.get_conn().await?;
        items::setup(&conn).await?;

        let tx = db_pool.begin(&mut conn).await?;
        tx.as_conn().batch_execute("UPDATE pg_temp.demo_items SET label = 'ready' WHERE id = 1").await?;

        tx.commit().await?;

        items::label(&conn, 1).await
    });

    let item_label = update_item_task.await??;
    anyhow::ensure!(item_label == "ready");

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Task committed {item_label}");
    }

    Ok(())
}
