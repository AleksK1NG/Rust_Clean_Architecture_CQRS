//! Outbox repository errors.

use crate::outbox::errors::OutboxError;

/// Log the database failure and preserve its cause.
pub(super) fn database_error(action: &'static str, database_failure: impl Into<anyhow::Error>) -> OutboxError {
    let database_failure = database_failure.into();
    tracing::error!(action, error = format!("{database_failure:#}"), "outbox database operation failed");
    OutboxError::Internal(database_failure.context(action))
}
