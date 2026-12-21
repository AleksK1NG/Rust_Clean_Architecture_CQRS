//! Compare static SQL, repeated bindings and a set-based upsert.
mod common;
#[path = "common/items.rs"]
mod items;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let mut tx = db_pool.begin(&mut conn).await?;
    tx.as_conn().batch_execute("CREATE INDEX ON pg_temp.demo_items (label)").await?;

    // Reuse a single statement for two ordered inserts.
    let insert_items_sql = "INSERT INTO pg_temp.demo_items VALUES ($1, $2)";
    let inserted_row_count = tx.execute_batch(insert_items_sql, &[&[&2_i32, &"second"], &[&3_i32, &"third"]]).await?;
    anyhow::ensure!(inserted_row_count == 2);

    let item_ids = vec![3_i32, 4];
    let item_labels = vec!["updated", "fourth"];
    anyhow::ensure!(item_ids.len() == item_labels.len());

    // Send both arrays in a single request.
    let query_handle = tx.as_conn();
    let upsert_items_statement = query_handle
        .prepare_cached(
            "INSERT INTO pg_temp.demo_items (id, label)
             SELECT * FROM UNNEST($1::int[], $2::text[])
             ON CONFLICT (id) DO UPDATE SET label = EXCLUDED.label RETURNING id",
        )
        .await?;

    let upserted_item_rows = query_handle.query(&upsert_items_statement, &[&item_ids, &item_labels]).await?;
    anyhow::ensure!(upserted_item_rows.len() == 2);

    tx.commit().await?;

    anyhow::ensure!(items::label(&conn, 3).await? == "updated");

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Inserted two rows, updated one and added a fourth");
    }

    Ok(())
}
