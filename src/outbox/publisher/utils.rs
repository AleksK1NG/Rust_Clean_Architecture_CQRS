//! Outbox publisher errors.

use crate::outbox::errors::OutboxError;
use crate::outbox::models::OutboxEvent;

/// Logs a publication error at the source and wraps it in [`OutboxError`].
pub(super) fn publish_error(action: &'static str, outbox_event: &OutboxEvent, publish_failure: impl Into<anyhow::Error>) -> OutboxError {
    let publish_failure = publish_failure.into();
    tracing::error!(
        action,
        event_id = %outbox_event.id,
        event_type = outbox_event.event_type,
        aggregate_id = %outbox_event.aggregate_id,
        error = format!("{publish_failure:#}"),
        "outbox event publish failed"
    );
    OutboxError::Internal(publish_failure.context(action))
}
