//! PostgreSQL connection pools backed by deadpool and tokio-postgres.
//!
//! Use [`DbPool`] for one endpoint, [`DbPools`] for separate writer and reader endpoints.
//! Each pool uses [`PostgresConfig`].
//!
//! Use [`DbPool::acquire`] and [`DbConnection::begin`] for manual control or
//! [`DbPool::in_transaction`] to finish an async closure automatically. Pass a borrowed
//! [`DbTransaction`] to each repository. Import [`DbExecutorExt`] for SQL strings and typed rows.
//! [`DbExecutor::as_conn`] also exposes prepared statements, streaming and COPY.
//!
//! Enable `macros` for `#[transactional(pool = self.pool, tx = tx)]` and `#[derive(PgRow)]`.
//! With `transaction-context`, `pool.executor()` chooses the current contextual transaction
//! or autocommit. `pool.transaction_executor()?` requires a transaction and never falls back.
//! Explicit transactions are only accessible through their borrows.
//!
//! A contextual transaction stays inside the current task. Spawned work must establish its own scope.
//! Treat [`DbError::CommitOutcomeUnknown`] as an unconfirmed result and reconcile before retrying.
//!
//! Optional features include SQLx migrations (`migrations`), Prometheus pool statistics
//! (`metrics`), and TLS through rustls (`tls`).

#![cfg_attr(
    feature = "macros",
    doc = r#"
## Invalid attribute usage

The transaction manager must know which pool owns the connection.

```compile_fail
#[pg_pool::transactional(tx = tx)]
async fn missing_pool() -> Result<(), pg_pool::DbError> {
    Ok(())
}
```

Synchronous functions cannot wait for the transaction to finish.

```compile_fail
#[pg_pool::transactional(pool = pool, tx = tx)]
fn synchronous(pool: &pg_pool::DbPool) -> Result<(), pg_pool::DbError> {
    Ok(())
}
```

Derived rows require named columns.

```compile_fail
#[derive(pg_pool::PgRow)]
struct TupleRow(i32);
```
"#
)]
#![forbid(unsafe_code)]

mod config;
mod connection;
#[cfg(feature = "transaction-context")]
pub mod context;
mod db_executor;
mod db_pool;
mod db_pools;
mod db_transaction;
mod db_tx_conn;
mod errors;
#[cfg(feature = "metrics")]
mod metrics;
#[cfg(feature = "migrations")]
mod migrations;
mod models;
mod options;
mod queries;
mod query;
mod utils;

pub use config::{DbPoolsConfig, PostgresConfig, PostgresSslMode};
pub use connection::DbConnection;
pub use db_executor::DbExecutor;
pub use db_pool::DbPool;
pub use db_pools::DbPools;
pub use db_transaction::{DbSavepoint, DbTransaction};
pub use db_tx_conn::DBTxConn;
pub use deadpool_postgres::{Object, Status, Transaction, tokio_postgres};
pub use errors::DbError;
#[cfg(feature = "metrics")]
pub use metrics::{DbPoolCollector, PoolStatusSource};
#[cfg(feature = "migrations")]
pub use migrations::run_migrations;
#[cfg(feature = "metrics")]
pub use models::NamedPoolStatus;
pub use models::ReadConsistency;
pub use options::TransactionOptions;
#[cfg(feature = "macros")]
pub use pg_pool_macros::{PgRow, transaction_context, transactional};
pub use query::DbExecutorExt;
pub use tokio_postgres as driver;
pub use tokio_postgres::IsolationLevel;
pub use utils::pool_builder::build_pg_config;
