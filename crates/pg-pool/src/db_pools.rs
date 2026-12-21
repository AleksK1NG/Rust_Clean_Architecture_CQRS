//! [`DbPools`]: Write to primary, read from a replica.

use std::time::Duration;

use deadpool_postgres::{Object, Status, Transaction};

use crate::config::DbPoolsConfig;
use crate::errors::DbError;
use crate::models::ReadConsistency;
use crate::utils::transaction::begin_transaction;
use crate::{DbPool, TransactionOptions};

/// Independently configured writer and reader endpoints.
#[derive(Clone)]
pub struct DbPools {
    write_pool: DbPool,
    read_pool: DbPool,
}

impl DbPools {
    /// It builds both pools. The connections open lazily; the start doesn't drop if the pgbouncer hasn't been raised yet.
    /// `application_name` is visible in `pg_stat_activity`.
    ///
    /// # Errors
    ///
    /// Wrong Pool Configuration or TLS.
    pub fn new(db_pools_config: &DbPoolsConfig, application_name: &str) -> anyhow::Result<Self> {
        Ok(Self {
            write_pool: DbPool::lazy(&db_pools_config.write, application_name)?,
            read_pool: DbPool::lazy(&db_pools_config.read, application_name)?,
        })
    }

    /// The writer endpoint, including its transaction settings.
    pub fn writer(&self) -> &DbPool {
        &self.write_pool
    }

    /// The reader endpoint. Use begin_read_only to enforce read-only SQL on a primary.
    pub fn reader(&self) -> &DbPool {
        &self.read_pool
    }

    /// Connection to primary.
    ///
    /// # Errors
    ///
    /// The pool was exhausted longer than `acquire_timeout` or failed to connect.
    #[tracing::instrument(name = "DbPools.get_write_conn", level = "debug", skip_all)]
    pub async fn get_write_conn(&self) -> Result<Object, DbError> {
        self.write_pool.get_conn().await
    }

    /// Reading connection: `read` pool or `write` pool at [`ReadConsistency::Strong`].
    ///
    /// # Errors
    ///
    /// The pool was exhausted longer than `acquire_timeout` or failed to connect.
    #[tracing::instrument(name = "DbPools.get_read_conn", level = "debug", skip_all)]
    pub async fn get_read_conn(&self, read_consistency: ReadConsistency) -> Result<Object, DbError> {
        if read_consistency == ReadConsistency::Strong {
            return self.get_write_conn().await;
        }

        self.read_pool.get_conn().await
    }

    /// Opens a read-write transaction with the `statement_timeout` write pool. Without `commit()`, it rolls back when it drops.
    ///
    /// # Errors
    ///
    /// The error is `BEGIN` or `set_config`.
    pub async fn begin_write<'conn>(&self, conn: &'conn mut Object) -> Result<Transaction<'conn>, DbError> {
        begin_transaction(conn, self.write_pool.statement_timeout, TransactionOptions::new()).await
    }

    /// Opens a read-only transaction with the `statement_timeout` reading pool.
    ///
    /// # Errors
    ///
    /// The error is `BEGIN` or `set_config`.
    pub async fn begin_read<'conn>(&self, conn: &'conn mut Object) -> Result<Transaction<'conn>, DbError> {
        begin_transaction(conn, self.read_pool.statement_timeout, TransactionOptions::new().read_only(true)).await
    }

    /// Verifies primary availability no longer than `timeout`.
    ///
    /// # Errors
    ///
    /// The connection is unavailable, the server did not respond or responded with an error.
    pub async fn ping_write(&self, timeout: Duration) -> anyhow::Result<()> {
        self.write_pool.ping(timeout).await
    }

    /// Checks the availability of a reading pool no longer than `timeout`.
    ///
    /// # Errors
    ///
    /// The connection is unavailable, the server did not respond or responded with an error.
    pub async fn ping_read(&self, timeout: Duration) -> anyhow::Result<()> {
        self.read_pool.ping(timeout).await
    }

    /// Size, free connections and queue of the recording pool.
    pub fn write_pool_status(&self) -> Status {
        self.write_pool.pool_status()
    }

    /// Size, free connections and queue of the reading pool.
    pub fn read_pool_status(&self) -> Status {
        self.read_pool.pool_status()
    }

    /// Closes both pools: new connection requests get an error, free connections are closed.
    pub fn close(&self) {
        self.write_pool.close();
        self.read_pool.close();
    }
}
