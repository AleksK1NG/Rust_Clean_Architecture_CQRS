//! Check the server, borrow a session and return it before closing the pool.
mod common;
use pg_pool::DbExecutor;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    db_pool.check_writable(std::time::Duration::from_secs(3)).await?;

    // Keep a cached statement on the connection that prepared it.
    let conn = db_pool.get_conn().await?;
    let query_handle = conn.as_conn();
    let database_name_statement = query_handle.prepare_cached("SELECT current_database()").await?;

    let database_row = query_handle.query_one(&database_name_statement, &[]).await?;

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Connected to {}", database_row.try_get::<_, String>(0)?);
    }

    drop(conn);

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Pool status {:?}", db_pool.pool_status());
    }

    db_pool.close();

    Ok(())
}
