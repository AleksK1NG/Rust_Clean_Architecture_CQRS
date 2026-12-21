//! Contract for publishing outbox events to a broker.

use async_trait::async_trait;

use crate::outbox::errors::OutboxError;
use crate::outbox::models::OutboxEvent;

/// Posts outbox events to an external broker.
#[async_trait]
pub trait OutboxPublisher: Send + Sync {
    /// Acknowledge a batch only after the broker accepts every record.
    /// An error can cause redelivery of records already accepted by the broker.
    async fn publish_outbox_events(&self, outbox_events: &[OutboxEvent]) -> Result<(), OutboxError>;
}
