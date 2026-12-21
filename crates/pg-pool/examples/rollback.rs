//! Compare an explicit rollback with dropping a transaction on an early return.
mod common;
#[path = "common/items.rs"]
mod items;
use pg_pool::{DbPool, Object, tokio_postgres::error::SqlState};

/// The second insert conflicts with the seed row. The error exits before commit.
async fn conflicting_insert(db_pool: &DbPool, conn: &mut Object) -> anyhow::Result<()> {
    let mut tx = db_pool.begin(conn).await?;

    tx.execute_batch("INSERT INTO pg_temp.demo_items VALUES ($1, 'new')", &[&[&2_i32], &[&1_i32]])
        .await?;

    tx.commit().await?;

    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let tx = db_pool.begin(&mut conn).await?;
    tx.as_conn().batch_execute("DELETE FROM pg_temp.demo_items").await?;

    tx.rollback().await?;
    anyhow::ensure!(items::label(&conn, 1).await? == "draft");

    // Accept only the intended failure, then verify the first insert was undone.
    let insert_error = conflicting_insert(&db_pool, &mut conn)
        .await
        .err()
        .ok_or_else(|| anyhow::anyhow!("expected a duplicate key"))?;
    anyhow::ensure!(
        insert_error
            .downcast_ref::<pg_pool::tokio_postgres::Error>()
            .and_then(|database_error| database_error.code())
            == Some(&SqlState::UNIQUE_VIOLATION)
    );

    let item_count_row = conn.query_one("SELECT count(*) FROM pg_temp.demo_items", &[]).await?;
    anyhow::ensure!(item_count_row.try_get::<_, i64>(0)? == 1);

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Both rollbacks preserved only the original row");
    }

    Ok(())
}
