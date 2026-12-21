use super::constants::{
    INVALID_EVENT_ID, INVALID_ORDER_SNAPSHOT, MISSING_EVENT_ID, MISSING_ORDER_PAYLOAD, UNEXPECTED_AGGREGATE_TYPE, UNEXPECTED_EVENT_TYPE, UNEXPECTED_KAFKA_KEY,
};
use crate::infra::kafka::{AGGREGATE_TYPE_HEADER, EVENT_ID_HEADER, EVENT_TYPE_HEADER, find_kafka_header_by_key};
use crate::orders::domain::{Order, OrderEventType, OrderSearchProjection};
use anyhow::Context;
use rdkafka::message::{BorrowedMessage, Message};

/// Reject inconsistent envelopes before updating the search projection.
pub(super) fn decode_order_event(kafka_message: &BorrowedMessage<'_>) -> anyhow::Result<OrderSearchProjection> {
    anyhow::ensure!(
        find_kafka_header_by_key(kafka_message, AGGREGATE_TYPE_HEADER).as_deref() == Some(OrderEventType::AGGREGATE_TYPE),
        UNEXPECTED_AGGREGATE_TYPE
    );

    let event_id_header = find_kafka_header_by_key(kafka_message, EVENT_ID_HEADER).context(MISSING_EVENT_ID)?;
    uuid::Uuid::parse_str(&event_id_header).context(INVALID_EVENT_ID)?;

    let order_aggregate: Order = serde_json::from_slice(kafka_message.payload().context(MISSING_ORDER_PAYLOAD)?)?;
    anyhow::ensure!(kafka_message.key() == Some(order_aggregate.id().to_string().as_bytes()), UNEXPECTED_KAFKA_KEY);

    let order_event_type = find_kafka_header_by_key(kafka_message, EVENT_TYPE_HEADER)
        .as_deref()
        .and_then(OrderEventType::from_name)
        .context(UNEXPECTED_EVENT_TYPE)?;
    anyhow::ensure!(order_aggregate.status() == order_event_type.expected_status(), INVALID_ORDER_SNAPSHOT);

    Ok(order_aggregate.into())
}
