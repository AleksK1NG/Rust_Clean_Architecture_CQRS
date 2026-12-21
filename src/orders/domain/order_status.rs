use super::constants::{CANCELLED_STATUS, COMPLETED_STATUS, CONFIRMED_STATUS, CREATED_STATUS, PAID_STATUS, PAYMENT_PENDING_STATUS, REFUND_PENDING_STATUS};
use super::{BillingKind, BillingStatus, OrderError, OrderEventType};
use serde::{Deserialize, Serialize};

/// Current state of the order.
///
/// - `created`: The order is awaiting confirmation.
/// - `confirmed`: The order can be paid.
/// - `payment_pending`: Payment is being processed.
/// - `paid`: Payment succeeded.
/// - `refund_pending`: A full refund is being processed.
/// - `cancelled`: The order was cancelled before payment or after a successful refund.
/// - `completed`: The paid order was marked complete.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Created,
    Confirmed,
    PaymentPending,
    Paid,
    RefundPending,
    Cancelled,
    Completed,
}

impl OrderStatus {
    /// Status name in PostgreSQL and search index.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => CREATED_STATUS,
            Self::Confirmed => CONFIRMED_STATUS,
            Self::PaymentPending => PAYMENT_PENDING_STATUS,
            Self::Paid => PAID_STATUS,
            Self::RefundPending => REFUND_PENDING_STATUS,
            Self::Cancelled => CANCELLED_STATUS,
            Self::Completed => COMPLETED_STATUS,
        }
    }

    /// Confirms a new order.
    pub(super) fn confirm(self) -> Result<Self, OrderError> {
        match self {
            Self::Created => Ok(Self::Confirmed),
            _ => Err(OrderError::InvalidTransition),
        }
    }

    /// Begins payment of the confirmed order.
    pub(super) fn request_payment(self) -> Result<Self, OrderError> {
        match self {
            Self::Confirmed => Ok(Self::PaymentPending),
            _ => Err(OrderError::InvalidTransition),
        }
    }

    /// Cancels an unpaid order or starts a refund.
    pub(super) fn cancel(self) -> Result<OrderEventType, OrderError> {
        match self {
            Self::Created | Self::Confirmed => Ok(OrderEventType::Cancelled),
            Self::Paid => Ok(OrderEventType::RefundRequested),
            _ => Err(OrderError::InvalidTransition),
        }
    }

    /// Finishes the paid order.
    pub(super) fn complete(self) -> Result<Self, OrderError> {
        match self {
            Self::Paid => Ok(Self::Completed),
            _ => Err(OrderError::InvalidTransition),
        }
    }

    /// Only a final outcome for the pending operation can change the order.
    pub(super) fn settle(self, billing_kind: BillingKind, billing_status: BillingStatus) -> Result<OrderEventType, OrderError> {
        match (self, billing_kind, billing_status) {
            (Self::PaymentPending, BillingKind::Payment, BillingStatus::Succeeded) => Ok(OrderEventType::Paid),
            (Self::PaymentPending, BillingKind::Payment, BillingStatus::Declined) => Ok(OrderEventType::PaymentDeclined),
            (Self::RefundPending, BillingKind::Refund, BillingStatus::Succeeded) => Ok(OrderEventType::Cancelled),
            (Self::RefundPending, BillingKind::Refund, BillingStatus::Declined) => Ok(OrderEventType::RefundDeclined),
            _ => Err(OrderError::InvalidTransition),
        }
    }
}
