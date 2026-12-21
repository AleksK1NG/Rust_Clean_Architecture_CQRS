//! Outbox storage contract.

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::outbox::errors::OutboxError;
use crate::outbox::models::{NewOutboxEvent, OutboxEvent, OutboxEventId};

/// Store events in the caller’s transaction. Hold the batch lock until publication and marking finish.
#[async_trait]
pub trait OutboxRepository: Send + Sync {
    /// Store the event and the current trace context in the caller’s transaction.
    async fn create_outbox_event(&self, new_outbox_event: &NewOutboxEvent) -> Result<(), OutboxError>;

    /// Lock up to `batch_limit` pending events in ID order using `FOR UPDATE SKIP LOCKED`.
    /// Hold row locks until the transaction ends and skip rows locked by other instances.
    async fn lock_unprocessed_outbox_events(&self, batch_limit: u32) -> Result<Vec<OutboxEvent>, OutboxError>;

    /// Marks events processed (`processed_at = now()`).
    async fn mark_outbox_events_processed_by_ids(&self, outbox_event_ids: &[OutboxEventId]) -> Result<(), OutboxError>;

    /// Delete up to `batch_limit` expired events and return the number deleted.
    async fn delete_outbox_events_processed_before(&self, processed_before: DateTime<Utc>, batch_limit: u32) -> Result<u64, OutboxError>;
}
