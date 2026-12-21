//! Keep an independent read separate from a transaction in another task.
mod common;
use pg_pool::Object;

/// Use a second session without depending on the first task's writes.
async fn backend_id(conn: Object) -> anyhow::Result<i32> {
    let backend_id_row = conn.query_one("SELECT pg_backend_pid()", &[]).await?;

    Ok(backend_id_row.try_get(0)?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;

    // Check out both sessions before scheduling either task.
    let mut conn = db_pool.get_conn().await?;
    let reader_connection = db_pool.get_conn().await?;

    let writer_task = tokio::spawn(async move {
        let tx = db_pool.begin(&mut conn).await?;

        let query_handle = tx.as_conn();
        let backend_id_statement = query_handle.prepare_cached("SELECT pg_backend_pid()").await?;
        let backend_id_row = query_handle.query_one(&backend_id_statement, &[]).await?;

        tx.commit().await?;

        Ok::<i32, anyhow::Error>(backend_id_row.try_get(0)?)
    });

    let reader_task = tokio::spawn(backend_id(reader_connection));

    // Join both tasks even if one fails.
    let (writer_result, reader_result) = tokio::join!(writer_task, reader_task);

    let writer_pid = writer_result??;
    let reader_pid = reader_result??;
    anyhow::ensure!(writer_pid != reader_pid);

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Writer PID {writer_pid}, reader PID {reader_pid}");
    }

    Ok(())
}
