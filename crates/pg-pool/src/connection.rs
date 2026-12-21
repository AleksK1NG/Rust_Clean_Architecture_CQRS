//! Checkouts remember the pool settings that belong to their connection.
use std::time::Duration;

use tokio::time::Instant;

use crate::{DBTxConn, DbError, DbExecutor, DbPool, DbTransaction, Object, TransactionOptions, options::within, utils::transaction::begin_transaction};

/// An exclusive checkout. Dropping the connection returns it to its original pool.
pub struct DbConnection {
    conn: Object,
    statement_timeout: Duration,
}

impl DbExecutor for DbConnection {
    fn as_conn(&self) -> DBTxConn<'_> {
        (&self.conn).into()
    }
}

impl DbConnection {
    /// Start a read-write transaction. Errors include BEGIN and local configuration failures.
    ///
    /// # Errors
    /// The server rejected BEGIN or the local statement timeout.
    pub async fn begin(&mut self) -> Result<DbTransaction<'_>, DbError> {
        self.begin_with(TransactionOptions::new()).await
    }

    /// Start a read-only transaction, even on a writer.
    ///
    /// # Errors
    /// The server rejected the read-only transaction or its local settings.
    pub async fn begin_read_only(&mut self) -> Result<DbTransaction<'_>, DbError> {
        self.begin_with(TransactionOptions::new().read_only(true)).await
    }

    /// Start a transaction using this checkout's pool limits and caller overrides.
    ///
    /// # Errors
    /// The deadline expired or PostgreSQL rejected the transaction settings.
    pub async fn begin_with(&mut self, options: TransactionOptions) -> Result<DbTransaction<'_>, DbError> {
        let transaction = begin_transaction(&mut self.conn, self.statement_timeout, options).await?;

        Ok(DbTransaction::new(transaction, options.deadline))
    }
}

impl DbPool {
    /// Obtain one checkout for queries or a manually managed transaction.
    ///
    /// # Errors
    /// The pool is closed, timed out or cannot establish a connection.
    pub async fn acquire(&self) -> Result<DbConnection, DbError> {
        self.acquire_until(None).await
    }

    /// Limit both checkout and connection creation by the same optional deadline.
    ///
    /// # Errors
    /// The deadline expired or the pool could not issue a connection.
    pub async fn acquire_until(&self, deadline: impl Into<Option<Instant>>) -> Result<DbConnection, DbError> {
        let conn = within(deadline.into(), self.get_conn()).await?;

        Ok(DbConnection {
            conn,
            statement_timeout: self.statement_timeout,
        })
    }

    /// Commit on success and explicitly roll back on error. Never replays the operation.
    ///
    /// # Errors
    /// Returns application and database failures as described by [`Self::in_transaction_with`].
    pub async fn in_transaction<T, E, F>(&self, operation: F) -> Result<T, E>
    where
        F: AsyncFnOnce(&DbTransaction<'_>) -> Result<T, E>,
        E: From<DbError> + Into<anyhow::Error>,
    {
        self.in_transaction_with(TransactionOptions::new(), operation).await
    }

    /// Apply one deadline to acquisition, setup and the body. The body borrows the transaction.
    ///
    /// # Errors
    /// Returns the original application error unless rollback also failed. An unconfirmed
    /// commit must be reconciled before the caller considers retrying.
    pub async fn in_transaction_with<T, E, F>(&self, options: TransactionOptions, operation: F) -> Result<T, E>
    where
        F: AsyncFnOnce(&DbTransaction<'_>) -> Result<T, E>,
        E: From<DbError> + Into<anyhow::Error>,
    {
        let mut conn = self.acquire_until(options.deadline).await?;

        let tx = conn.begin_with(options).await?;

        match within(options.deadline, operation(&tx)).await {
            Ok(output) => {
                tx.commit().await?;

                Ok(output)
            }
            Err(error) => Err(DbError::after_rollback(error, tx.rollback().await)),
        }
    }
}
