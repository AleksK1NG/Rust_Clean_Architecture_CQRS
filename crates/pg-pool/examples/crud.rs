//! Insert, read, update and delete an item with bound parameters.
mod common;
#[path = "common/items.rs"]
mod items;
use pg_pool::{DbExecutor, tokio_postgres::types::Type};

#[derive(Debug)]
struct Item {
    id: i32,
    label: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    // RETURNING gives the inserted row to the caller.
    let query_handle = conn.as_conn();
    let insert_item_statement = query_handle
        .prepare_typed_cached("INSERT INTO pg_temp.demo_items VALUES ($1, $2) RETURNING id, label", &[Type::INT4, Type::TEXT])
        .await?;

    let inserted_item_row = query_handle.query_one(&insert_item_statement, &[&2_i32, &"second"]).await?;
    let inserted_item = Item {
        id: inserted_item_row.try_get("id")?,
        label: inserted_item_row.try_get("label")?,
    };

    let list_items_statement = query_handle.prepare_cached("SELECT id FROM pg_temp.demo_items ORDER BY id").await?;
    let item_rows = query_handle.query(&list_items_statement, &[]).await?;
    anyhow::ensure!(item_rows.len() == 2 && inserted_item.label == "second");

    let update_label_statement = query_handle.prepare_cached("UPDATE pg_temp.demo_items SET label = $2 WHERE id = $1").await?;
    let updated_row_count = query_handle.execute(&update_label_statement, &[&inserted_item.id, &"changed"]).await?;
    anyhow::ensure!(updated_row_count == 1 && items::label(&conn, inserted_item.id).await? == "changed");

    let delete_item_statement = query_handle.prepare_cached("DELETE FROM pg_temp.demo_items WHERE id = $1").await?;
    let deleted_row_count = query_handle.execute(&delete_item_statement, &[&inserted_item.id]).await?;
    anyhow::ensure!(deleted_row_count == 1);

    // A missing row is a normal result for query_opt.
    let find_item_statement = query_handle.prepare_cached("SELECT id FROM pg_temp.demo_items WHERE id = $1").await?;
    let deleted_item_row = query_handle.query_opt(&find_item_statement, &[&inserted_item.id]).await?;
    anyhow::ensure!(deleted_item_row.is_none());

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Inserted {inserted_item:?}, updated it and verified deletion");
    }

    Ok(())
}
