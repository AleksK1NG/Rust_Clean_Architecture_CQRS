// Kafka outbox publisher.
pub(super) const SERIALIZE_PAYLOAD_ERROR: &str = "serialize outbox event payload";
pub(super) const ENQUEUE_EVENT_ERROR: &str = "enqueue outbox event";
pub(super) const AWAIT_DELIVERY_ERROR: &str = "await outbox event delivery";
pub(super) const DELIVER_EVENT_ERROR: &str = "deliver outbox event";
