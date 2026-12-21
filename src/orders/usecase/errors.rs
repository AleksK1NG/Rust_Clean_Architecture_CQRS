//! Failures reported by order use cases.

use super::constants::{INTERNAL_MESSAGE, INVALID_STORED_ORDER_MESSAGE, NOT_FOUND_MESSAGE};
use crate::orders::domain::{BillingOperationId, OrderError};
use crate::outbox::errors::OutboxError;
use pg_pool::DbError;
use thiserror::Error;

/// Error of the domain or its outgoing port.
#[derive(Debug, Error)]
pub enum OrdersError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{}", NOT_FOUND_MESSAGE)]
    NotFound,
    #[error(transparent)]
    Domain(#[from] OrderError),
    #[error("{service} is unavailable")]
    Dependency {
        service: &'static str,
        #[source]
        cause: anyhow::Error,
    },
    #[error("{}", INVALID_STORED_ORDER_MESSAGE)]
    InvalidStoredOrder(#[source] anyhow::Error),
    #[error("invalid stored billing operation {operation_id}")]
    InvalidStoredBillingOperation {
        operation_id: BillingOperationId,
        #[source]
        cause: anyhow::Error,
    },
    #[error("{}", INTERNAL_MESSAGE)]
    Internal(#[source] anyhow::Error),
}

impl OrdersError {
    /// Stores details of the internal failure for logging.
    pub fn internal(error: impl Into<anyhow::Error>) -> Self {
        Self::Internal(error.into())
    }

    /// Maintains the cause of external service failure.
    pub fn dependency(service_name: &'static str, error: impl Into<anyhow::Error>) -> Self {
        Self::Dependency {
            service: service_name,
            cause: error.into(),
        }
    }
}

impl From<DbError> for OrdersError {
    fn from(error: DbError) -> Self {
        Self::internal(error)
    }
}

impl From<OutboxError> for OrdersError {
    fn from(error: OutboxError) -> Self {
        Self::internal(error)
    }
}
