//! Commit a state change and an event together. Publish only after commit.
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
    query_handle.batch_execute("CREATE TEMP TABLE demo_events(item_id INT, event TEXT)").await?;

    // The lock protects the transition until both writes finish.
    let lock_item_statement = query_handle
        .prepare_cached("SELECT label FROM pg_temp.demo_items WHERE id = $1 FOR UPDATE")
        .await?;
    let locked_item_row = query_handle.query_one(&lock_item_statement, &[&1_i32]).await?;
    anyhow::ensure!(locked_item_row.try_get::<_, String>(0)? == "draft");

    let update_item_statement = query_handle
        .prepare_cached("UPDATE pg_temp.demo_items SET label = 'ready' WHERE id = $1")
        .await?;
    query_handle.execute(&update_item_statement, &[&1_i32]).await?;

    let insert_event_statement = query_handle.prepare_cached("INSERT INTO pg_temp.demo_events VALUES ($1, $2)").await?;
    query_handle.execute(&insert_event_statement, &[&1_i32, &"ItemReady"]).await?;

    tx.commit().await?;

    let item_label = items::label(&conn, 1).await?;
    let outbox_row = conn.query_one("SELECT event FROM pg_temp.demo_events WHERE item_id = 1", &[]).await?;
    let event_name: String = outbox_row.try_get(0)?;
    anyhow::ensure!(item_label == "ready" && event_name == "ItemReady");

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Committed {item_label} with event {event_name}");
    }

    Ok(())
}
