use super::OrderStatus;
use super::constants::{
    CANCELLED_EVENT, COMPLETED_EVENT, CONFIRMED_EVENT, CREATED_EVENT, PAID_EVENT, PAYMENT_DECLINED_EVENT, PAYMENT_REQUESTED_EVENT, REFUND_DECLINED_EVENT,
    REFUND_REQUESTED_EVENT,
};

/// Events published to the outbox and consumed by the search projection.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum OrderEventType {
    Created,
    Confirmed,
    PaymentRequested,
    Paid,
    PaymentDeclined,
    RefundRequested,
    RefundDeclined,
    Cancelled,
    Completed,
}

impl OrderEventType {
    /// Aggregate type shared by outbox records and Kafka headers.
    pub const AGGREGATE_TYPE: &'static str = "order";

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => CREATED_EVENT,
            Self::Confirmed => CONFIRMED_EVENT,
            Self::PaymentRequested => PAYMENT_REQUESTED_EVENT,
            Self::Paid => PAID_EVENT,
            Self::PaymentDeclined => PAYMENT_DECLINED_EVENT,
            Self::RefundRequested => REFUND_REQUESTED_EVENT,
            Self::RefundDeclined => REFUND_DECLINED_EVENT,
            Self::Cancelled => CANCELLED_EVENT,
            Self::Completed => COMPLETED_EVENT,
        }
    }

    pub fn from_name(event_name: &str) -> Option<Self> {
        [
            Self::Created,
            Self::Confirmed,
            Self::PaymentRequested,
            Self::Paid,
            Self::PaymentDeclined,
            Self::RefundRequested,
            Self::RefundDeclined,
            Self::Cancelled,
            Self::Completed,
        ]
        .into_iter()
        .find(|order_event_type| order_event_type.as_str() == event_name)
    }

    pub fn expected_status(self) -> OrderStatus {
        match self {
            Self::Created => OrderStatus::Created,
            Self::Confirmed => OrderStatus::Confirmed,
            Self::PaymentRequested => OrderStatus::PaymentPending,
            Self::Paid => OrderStatus::Paid,
            Self::PaymentDeclined => OrderStatus::Confirmed,
            Self::RefundRequested => OrderStatus::RefundPending,
            Self::RefundDeclined => OrderStatus::Paid,
            Self::Cancelled => OrderStatus::Cancelled,
            Self::Completed => OrderStatus::Completed,
        }
    }
}
