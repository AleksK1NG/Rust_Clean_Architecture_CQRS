use crate::orders::domain::{Order, OrderEventType};
use crate::orders::usecase::OrdersError;
use crate::outbox::models::{NewOutboxEvent, OutboxEventId};

/// Builds order snapshots for the transactional outbox.
pub(in crate::orders::usecase) struct OrderOutboxEvent;

impl OrderOutboxEvent {
    pub fn created(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::Created)
    }

    pub fn confirmed(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::Confirmed)
    }

    pub fn payment_requested(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::PaymentRequested)
    }

    pub fn completed(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::Completed)
    }

    pub fn from_event_type(order: &Order, order_event_type: OrderEventType) -> Result<NewOutboxEvent, OrdersError> {
        debug_assert_eq!(order.status(), order_event_type.expected_status());

        Ok(NewOutboxEvent {
            id: OutboxEventId::new_v7(),
            aggregate_type: OrderEventType::AGGREGATE_TYPE,
            aggregate_id: order.id().as_uuid(),
            event_type: order_event_type.as_str(),
            payload: serde_json::to_value(order).map_err(OrdersError::internal)?,
        })
    }
}
