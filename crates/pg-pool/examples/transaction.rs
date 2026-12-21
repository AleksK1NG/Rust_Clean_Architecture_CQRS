//! Read your own write and verify it after commit.
mod common;
#[path = "common/items.rs"]
mod items;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let tx = db_pool.begin(&mut conn).await?;
    let query_handle = tx.as_conn();
    let update_label_statement = query_handle.prepare_cached("UPDATE pg_temp.demo_items SET label = $1 WHERE id = 1").await?;

    query_handle.execute(&update_label_statement, &[&"ready"]).await?;
    anyhow::ensure!(items::label(&tx, 1).await? == "ready");

    tx.commit().await?;

    let item_label = items::label(&conn, 1).await?;
    anyhow::ensure!(item_label == "ready");

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Committed label {item_label}");
    }

    Ok(())
}
