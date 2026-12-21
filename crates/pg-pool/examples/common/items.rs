//! Session-local fixture. Keep the same checkout for setup and use.
use pg_pool::DbExecutor;

/// Seed one item without touching persistent tables.
pub async fn setup(db_executor: &dyn DbExecutor) -> anyhow::Result<()> {
    db_executor
        .as_conn()
        .batch_execute(
            "CREATE TEMP TABLE demo_items (id INT PRIMARY KEY, label TEXT NOT NULL);
             INSERT INTO pg_temp.demo_items VALUES (1, 'draft')",
        )
        .await?;

    Ok(())
}

/// Read a label in autocommit or through the caller's transaction.
pub async fn label(db_executor: &dyn DbExecutor, item_id: i32) -> anyhow::Result<String> {
    let query_handle = db_executor.as_conn();
    let item_label_statement = query_handle.prepare_cached("SELECT label FROM pg_temp.demo_items WHERE id = $1").await?;

    let item_row = query_handle.query_one(&item_label_statement, &[&item_id]).await?;

    Ok(item_row.try_get(0)?)
}
