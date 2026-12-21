//! [`DbPool`]: One pool of service connections.

use std::time::Duration;

use anyhow::{Context, ensure};
use deadpool_postgres::{Object, Pool, Status};

use crate::config::PostgresConfig;
use crate::db_transaction::DbTransaction;
use crate::errors::DbError;
use crate::queries::CAN_WRITE_SQL;
use crate::utils::pool_builder::build_pool;
use crate::utils::transaction::{begin_transaction, ping_pool};

/// The pool of connections of the service and `statement_timeout` of its transactions.
#[derive(Clone)]
pub struct DbPool {
    pool: Pool,
    #[cfg(feature = "transaction-context")]
    pub(crate) identity: std::sync::Arc<()>,
    pub(crate) statement_timeout: Duration,
}

impl DbPool {
    /// It builds a pool and immediately takes one connection: inaccessible Postgres is a service start error, not the first request.
    /// `application_name` is visible in `pg_stat_activity`.
    ///
    /// # Errors
    ///
    /// Incorrect configuration, Postgres is not available longer than `connect_timeout`, incorrect credentials.
    #[tracing::instrument(name = "DbPool.connect", skip_all)]
    pub async fn connect(postgres_config: &PostgresConfig, application_name: &str) -> anyhow::Result<Self> {
        let db_pool = Self::lazy(postgres_config, application_name)?;

        db_pool.ping(postgres_config.connect_timeout()).await.context("connect to postgres")?;

        Ok(db_pool)
    }

    pub(crate) fn lazy(postgres_config: &PostgresConfig, application_name: &str) -> anyhow::Result<Self> {
        postgres_config.validate("postgres")?;

        Ok(Self {
            #[cfg(feature = "transaction-context")]
            identity: std::sync::Arc::new(()),
            pool: build_pool(postgres_config, application_name)?,
            statement_timeout: postgres_config.statement_timeout(),
        })
    }

    /// Workers acquire a connection on each poll, so keep this span at debug level.
    ///
    /// # Errors
    ///
    /// The pool was exhausted longer than `acquire_timeout` or failed to connect.
    #[tracing::instrument(name = "DbPool.get_conn", level = "debug", skip_all)]
    pub async fn get_conn(&self) -> Result<Object, DbError> {
        Ok(self.pool.get().await?)
    }

    /// Starts a read-write transaction with the pool's statement timeout.
    /// Dropping the transaction without committing rolls it back.
    ///
    /// # Errors
    ///
    /// The server rejects the transaction or setting its local statement timeout fails.
    #[tracing::instrument(name = "DbPool.begin", level = "debug", skip_all)]
    pub async fn begin<'conn>(&self, connection: &'conn mut Object) -> Result<DbTransaction<'conn>, DbError> {
        let transaction = begin_transaction(connection, self.statement_timeout, Default::default()).await?;

        Ok(DbTransaction::new(transaction, None))
    }

    /// Checks that the endpoint accepts writes within the supplied timeout.
    ///
    /// # Errors
    ///
    /// The pool cannot provide a writable connection, or the timeout elapses.
    pub async fn check_writable(&self, timeout: Duration) -> anyhow::Result<()> {
        tokio::time::timeout(timeout, async {
            let connection = self.get_conn().await?;
            let writability_row = connection.query_one(CAN_WRITE_SQL, &[]).await?;
            ensure!(writability_row.try_get::<_, bool>(0)?, "PostgreSQL endpoint is read-only");

            Ok(())
        })
        .await
        .context("check writable PostgreSQL: timed out")?
    }

    /// Checks that the pool issues the connection and Postgres responds, no longer than `timeout`.
    ///
    /// # Errors
    ///
    /// There is no free connection, Postgres did not respond or responded with an error.
    pub async fn ping(&self, timeout: Duration) -> anyhow::Result<()> {
        ping_pool(&self.pool, timeout).await
    }

    /// Size, free connections and pool queue.
    pub fn pool_status(&self) -> Status {
        self.pool.status()
    }

    /// Closes the pool: new `get_conn()` receives an error, free connections are closed.
    pub fn close(&self) {
        self.pool.close();
    }
}
