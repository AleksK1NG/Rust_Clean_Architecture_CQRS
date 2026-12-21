//! Pipeline two independent reads on a single transaction.
mod common;
#[path = "common/items.rs"]
mod items;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let tx = db_pool.begin(&mut conn).await?;
    tx.as_conn().batch_execute("INSERT INTO pg_temp.demo_items VALUES (2, 'ready')").await?;

    // Both futures borrow tx. An error exits before commit.
    let (draft_label, ready_label) = tokio::try_join!(items::label(&tx, 1), items::label(&tx, 2))?;

    tx.commit().await?;

    anyhow::ensure!(draft_label == "draft" && ready_label == "ready");

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Read {draft_label} and {ready_label}");
    }

    Ok(())
}
