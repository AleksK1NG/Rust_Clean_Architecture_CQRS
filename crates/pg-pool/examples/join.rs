//! Wait for both reads before handling either result.
mod common;
#[path = "common/items.rs"]
mod items;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    // Both futures borrow the same session and complete in this task.
    let (item_label_result, item_count_result) = tokio::join!(items::label(&conn, 1), conn.query_one("SELECT count(*) FROM pg_temp.demo_items", &[]));

    let item_label = item_label_result?;
    let item_count: i64 = item_count_result?.try_get(0)?;
    anyhow::ensure!(item_label == "draft" && item_count == 1);

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Found {item_count} item labelled {item_label}");
    }

    Ok(())
}
