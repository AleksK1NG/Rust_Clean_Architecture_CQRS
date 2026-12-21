mod config;
use config::config;
use pg_pool::DbPool;

/// Check connectivity once at startup.
pub async fn pool() -> anyhow::Result<DbPool> {
    DbPool::connect(&config()?, env!("CARGO_BIN_NAME")).await
}
