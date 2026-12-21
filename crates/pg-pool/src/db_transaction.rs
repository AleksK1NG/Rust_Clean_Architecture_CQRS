//! Transactions and savepoints that borrow a single PostgreSQL session.

use deadpool_postgres::Transaction;
use tokio_postgres::{Error, types::ToSql};

use crate::{DBTxConn, DbError, options::check_deadline};
use tokio::time::Instant;

/// Owns an open transaction. When you exit without a commit, the transaction rolls back.
pub struct DbTransaction<'conn> {
    transaction: Transaction<'conn>,
    deadline: Option<Instant>,
}

impl<'conn> DbTransaction<'conn> {
    /// Accepts an open transaction.
    pub(crate) fn new(transaction: Transaction<'conn>, deadline: Option<Instant>) -> Self {
        Self { transaction, deadline }
    }

    /// Borrows a transaction to execute requests within it.
    pub fn as_conn(&self) -> DBTxConn<'_> {
        DBTxConn::from(&self.transaction)
    }

    /// Commit and release the exclusive borrow of the connection.
    ///
    /// # Errors
    ///
    /// Returns an expired deadline before sending, a server error, or an unknown outcome after loss of acknowledgement.
    pub async fn commit(self) -> Result<(), DbError> {
        check_deadline(self.deadline)?;

        self.transaction.commit().await.map_err(DbError::commit)
    }

    /// Open a nested unit on this connection. The outer transaction owns final commit.
    ///
    /// # Errors
    /// PostgreSQL rejected the savepoint.
    pub async fn savepoint(&mut self) -> Result<DbSavepoint<'_>, DbError> {
        let transaction = self.transaction.transaction().await?;

        Ok(DbSavepoint(transaction))
    }

    /// Executes one cached statement for each parameter set in input order.
    ///
    /// An empty input returns zero. This method leaves transaction ownership with the caller.
    ///
    /// # Errors
    ///
    /// Stops on the first preparation, encoding, or execution error. Roll back the entire
    /// transaction on any error, including client-side errors that leave the transaction open.
    pub async fn execute_batch(&mut self, sql: &str, parameter_sets: &[&[&(dyn ToSql + Sync)]]) -> Result<u64, Error> {
        if parameter_sets.is_empty() {
            return Ok(0);
        }

        let batch_statement = self.transaction.prepare_cached(sql).await?;
        let mut affected_rows = 0;

        for row_parameters in parameter_sets {
            affected_rows += self.transaction.execute(&batch_statement, row_parameters).await?;
        }

        Ok(affected_rows)
    }

    /// Rolls back the transaction and releases the connection borrow.
    ///
    /// # Errors
    ///
    /// Returns an error if PostgreSQL cannot confirm the rollback.
    pub async fn rollback(self) -> Result<(), DbError> {
        self.transaction.rollback().await.map_err(Into::into)
    }
}

/// A nested transaction. Dropping it rolls back to its savepoint.
pub struct DbSavepoint<'conn>(Transaction<'conn>);

impl crate::DbExecutor for DbSavepoint<'_> {
    fn as_conn(&self) -> DBTxConn<'_> {
        (&self.0).into()
    }
}

impl DbSavepoint<'_> {
    /// Keep the changes in the outer transaction.
    ///
    /// # Errors
    /// The server rejected RELEASE SAVEPOINT.
    pub async fn release(self) -> Result<(), DbError> {
        self.0.commit().await.map_err(Into::into)
    }

    /// Undo changes since the savepoint.
    ///
    /// # Errors
    /// The server could not confirm the rollback.
    pub async fn rollback(self) -> Result<(), DbError> {
        self.0.rollback().await.map_err(Into::into)
    }
}
