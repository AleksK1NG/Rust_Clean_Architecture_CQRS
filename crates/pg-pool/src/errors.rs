//! Database access errors. A failed acknowledgement is not proof of rollback.

use deadpool_postgres::PoolError;
use tokio_postgres::{Error, error::SqlState};

/// Failures while acquiring, using or finishing a database session.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DbError {
    #[error("database pool is unavailable")]
    Pool(#[from] PoolError),
    #[error(transparent)]
    Postgres(#[from] Error),
    #[error("failed to convert PostgreSQL row")]
    Decode(#[source] anyhow::Error),
    #[error("database deadline exceeded")]
    DeadlineExceeded,
    #[error("transaction timeout exceeds the PostgreSQL millisecond range")]
    InvalidTimeout,
    #[error("unsupported transaction isolation level")]
    UnsupportedIsolation,
    #[error("lost the PostgreSQL commit acknowledgement, outcome unknown")]
    CommitOutcomeUnknown(#[source] Error),
    #[error("operation failed: {operation}. Rollback also failed: {rollback}")]
    Rollback {
        #[source]
        operation: anyhow::Error,
        rollback: Box<DbError>,
    },
    #[error("install pg_pool::context::scope or #[transaction_context] before start_transaction")]
    TransactionContextMissing,
    #[error("this query requires an active transaction")]
    TransactionRequired,
    #[error("a transaction is already active in this scope")]
    TransactionAlreadyActive,
    #[error("the active transaction belongs to a different pool")]
    TransactionPoolMismatch,
    #[error("another operation is using this transaction")]
    TransactionBusy,
    #[error("this transaction is no longer active")]
    TransactionClosed,
    #[error("a failed or cancelled operation requires rollback")]
    RollbackRequired,
}

impl DbError {
    /// PostgreSQL returned an error response, or transport failed before confirmation.
    pub(crate) fn commit(error: Error) -> Self {
        if error.as_db_error().is_some() && !error.code().is_some_and(|state| state.code().starts_with("08")) {
            Self::Postgres(error)
        } else {
            Self::CommitOutcomeUnknown(error)
        }
    }

    /// Keep the original application error when rollback succeeds.
    pub(crate) fn after_rollback<E: From<Self> + Into<anyhow::Error>>(operation: E, rollback: Result<(), Self>) -> E {
        match rollback {
            Ok(()) => operation,
            Err(rollback) => Self::Rollback {
                operation: operation.into(),
                rollback: Box::new(rollback),
            }
            .into(),
        }
    }

    /// Server code, including failures encountered while connecting.
    pub fn sql_state(&self) -> Option<&SqlState> {
        match self {
            Self::Pool(PoolError::Backend(error)) | Self::Postgres(error) | Self::CommitOutcomeUnknown(error) => error.code(),
            _ => None,
        }
    }

    /// Whether availability may recover. This never authorizes replaying a write.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Pool(PoolError::Timeout(_)) => true,
            Self::Pool(PoolError::Backend(error)) | Self::Postgres(error) => {
                let io_failure = std::error::Error::source(error).is_some_and(|source| source.is::<std::io::Error>());

                error.is_closed()
                    || io_failure
                    || error.code().is_some_and(|state| {
                        state.code().starts_with("08")
                            || *state == SqlState::QUERY_CANCELED
                            || *state == SqlState::ADMIN_SHUTDOWN
                            || *state == SqlState::CANNOT_CONNECT_NOW
                            || *state == SqlState::READ_ONLY_SQL_TRANSACTION
                    })
            }
            _ => false,
        }
    }
}
