//! Move shared dependencies into a task and borrow a connection inside it.
mod common;
use pg_pool::DbExecutor;
use std::sync::Arc;

struct DatabaseRepository;

impl DatabaseRepository {
    async fn name(&self, db_executor: &dyn DbExecutor) -> anyhow::Result<String> {
        let query_handle = db_executor.as_conn();
        let database_name_statement = query_handle.prepare_cached("SELECT current_database()").await?;

        let database_row = query_handle.query_one(&database_name_statement, &[]).await?;

        Ok(database_row.try_get(0)?)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = Arc::new(common::pool().await?);
    let database_repository = Arc::new(DatabaseRepository);

    // Clone ownership handles. The parent keeps its own handles.
    let task_db_pool = Arc::clone(&db_pool);
    let task_database_repository = Arc::clone(&database_repository);

    let database_name_task = tokio::spawn(async move {
        let conn = task_db_pool.get_conn().await?;

        task_database_repository.name(&conn).await
    });

    // First handle task failure, then propagate a repository failure.
    let database_name_result = database_name_task.await?;
    let database_name = database_name_result?;

    #[expect(clippy::print_stderr, reason = "The example prints its result to the terminal")]
    {
        eprintln!("Repository read database {database_name}");
    }

    Ok(())
}
