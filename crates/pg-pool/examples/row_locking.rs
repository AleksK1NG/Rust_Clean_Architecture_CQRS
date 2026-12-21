//! Two sessions compete for work. Use a disposable database with CREATE privileges.
mod common;
use pg_pool::DbTransaction;

/// Skip rows held by another worker. A transaction keeps the lock after this call.
async fn claim(tx: &DbTransaction<'_>, jobs_table: &str) -> anyhow::Result<Option<i32>> {
    let query_handle = tx.as_conn();
    let claim_job_sql = format!("SELECT id FROM {jobs_table} ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED");
    let claim_job_statement = query_handle.prepare_cached(&claim_job_sql).await?;

    let job_row = query_handle.query_opt(&claim_job_statement, &[]).await?;

    Ok(job_row.map(|job_row| job_row.try_get(0)).transpose()?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut first_connection = db_pool.get_conn().await?;
    let mut second_connection = db_pool.get_conn().await?;

    // Only a server-generated integer enters this identifier. Both sessions need visibility.
    let transaction_id_row = first_connection.query_one("SELECT txid_current()", &[]).await?;
    let jobs_table = format!("public.pg_pool_demo_{}", transaction_id_row.try_get::<_, i64>(0)?);

    first_connection
        .batch_execute(&format!(
            "CREATE TABLE {jobs_table}(id INT PRIMARY KEY); INSERT INTO {jobs_table} VALUES (1), (2)"
        ))
        .await?;

    let locking_result: anyhow::Result<()> = async {
        let first_transaction = db_pool.begin(&mut first_connection).await?;
        let second_transaction = db_pool.begin(&mut second_connection).await?;

        let first_job_id = claim(&first_transaction, &jobs_table).await?;
        anyhow::ensure!(first_job_id == Some(1));

        let second_job_id = claim(&second_transaction, &jobs_table).await?;
        anyhow::ensure!(second_job_id == Some(2));

        first_transaction.rollback().await?;

        let released_job_id = claim(&second_transaction, &jobs_table).await?;
        anyhow::ensure!(released_job_id == Some(1));

        second_transaction.commit().await?;

        Ok(())
    }
    .await;

    // Run cleanup on the normal and error paths.
    first_connection.batch_execute(&format!("DROP TABLE {jobs_table}")).await?;

    locking_result?;

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Worker B skipped row 1 and acquired it after rollback");
    }

    Ok(())
}
