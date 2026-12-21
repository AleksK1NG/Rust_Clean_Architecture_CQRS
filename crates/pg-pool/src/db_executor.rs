//! Borrow a query handle without transferring ownership of the transaction.

use crate::{DBTxConn, DbTransaction, Object, Transaction};

/// A pooled connection or an open transaction accepted by a repository.
///
/// Accept `&dyn DbExecutor` when autocommit is valid. Require `&DbTransaction<'_>`
/// when a lock must outlive a statement. Only the owner can commit or roll back.
pub trait DbExecutor: Send + Sync {
    /// Borrows the current session without acquiring another connection.
    fn as_conn(&self) -> DBTxConn<'_>;
}

impl DbExecutor for Object {
    fn as_conn(&self) -> DBTxConn<'_> {
        self.into()
    }
}

impl DbExecutor for DbTransaction<'_> {
    fn as_conn(&self) -> DBTxConn<'_> {
        DbTransaction::as_conn(self)
    }
}

impl DbExecutor for Transaction<'_> {
    fn as_conn(&self) -> DBTxConn<'_> {
        self.into()
    }
}
