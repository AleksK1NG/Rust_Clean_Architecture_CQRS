//! Outbox event models.

use std::collections::HashMap;
use std::fmt;

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Stable event ID carried in the Kafka `event_id` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OutboxEventId(pub Uuid);

impl OutboxEventId {
    /// Generates a new identifier (UUID v7, used to sort the queue).
    pub fn new_v7() -> Self {
        Self(Uuid::now_v7())
    }
}

impl fmt::Display for OutboxEventId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// A new event. PostgreSQL sets `created_at` and the relay records `processed_at` after publication.
#[derive(Debug, Clone, PartialEq)]
pub struct NewOutboxEvent {
    pub id: OutboxEventId,
    /// Aggregate type, for example `order`.
    pub aggregate_type: &'static str,
    /// Aggregate ID used as the Kafka message key.
    pub aggregate_id: Uuid,
    /// Type of event (`order.created`).
    pub event_type: &'static str,
    pub payload: serde_json::Value,
}

/// An event selected for publication by the relay.
#[derive(Debug, Clone, PartialEq)]
pub struct OutboxEvent {
    pub id: OutboxEventId,
    pub aggregate_type: String,
    pub aggregate_id: Uuid,
    pub event_type: String,
    pub payload: serde_json::Value,
    /// W3C trace headers captured when the event was recorded.
    pub trace_context: HashMap<String, String>,
    pub created_at: DateTime<Utc>,
}
