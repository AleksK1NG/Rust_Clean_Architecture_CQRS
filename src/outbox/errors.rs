//! Outbox module errors.

use pg_pool::DbError;

/// Outbox recording errors.
#[derive(Debug, thiserror::Error)]
pub enum OutboxError {
    /// Infrastructure Error (DB, payload serialization).
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<DbError> for OutboxError {
    fn from(error: DbError) -> Self {
        Self::Internal(error.into())
    }
}

impl From<tokio_postgres::Error> for OutboxError {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::Internal(error.into())
    }
}
