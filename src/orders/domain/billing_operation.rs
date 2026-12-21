use super::constants::{DECLINED_BILLING_STATUS, PAYMENT_KIND, PENDING_BILLING_STATUS, REFUND_KIND, SUCCEEDED_BILLING_STATUS};
use super::{BillingOperationId, Order, OrderError, OrderId};
use super::{Currency, Money, OrderVersion};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Billing action. `payment` charges the full order amount and `refund` returns it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingKind {
    Payment,
    Refund,
}

impl BillingKind {
    /// Stable storage name for this operation kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Payment => PAYMENT_KIND,
            Self::Refund => REFUND_KIND,
        }
    }
}

/// Processing status of the billing operation.
///
/// - `pending`: A final result has not been recorded.
/// - `succeeded`: The billing provider completed the operation successfully.
/// - `declined`: The billing provider declined the operation.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingStatus {
    Pending,
    Succeeded,
    Declined,
}

impl BillingStatus {
    /// Stable storage name for the provider outcome.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => PENDING_BILLING_STATUS,
            Self::Succeeded => SUCCEEDED_BILLING_STATUS,
            Self::Declined => DECLINED_BILLING_STATUS,
        }
    }
}

/// A payment or refund for the full order amount.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BillingSnapshot {
    /// ID shared by the Orders service and the billing provider for this operation.
    pub id: BillingOperationId,
    /// ID of the order associated with the operation.
    pub order_id: OrderId,
    /// Older settled operations predate revision tracking.
    #[serde(skip)]
    pub order_version: Option<OrderVersion>,
    /// Whether this operation is a payment or a refund.
    pub kind: BillingKind,
    /// Current processing status.
    pub status: BillingStatus,
    /// ID of the original payment for a refund.
    pub payment_id: Option<BillingOperationId>,
    /// Amount to charge or refund, in minor currency units such as cents for USD.
    pub amount: Money,
    /// Three-letter currency code for the billing amount.
    pub currency: Currency,
}

/// A payment or a refund with a stable provider operation ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "BillingSnapshot")]
pub struct BillingOperation(BillingSnapshot);

impl BillingOperation {
    pub(crate) fn into_snapshot(self) -> BillingSnapshot {
        self.0
    }

    pub fn id(&self) -> BillingOperationId {
        self.0.id
    }

    pub fn order_id(&self) -> OrderId {
        self.0.order_id
    }

    pub fn order_version(&self) -> Option<OrderVersion> {
        self.0.order_version
    }

    pub fn kind(&self) -> BillingKind {
        self.0.kind
    }

    pub fn status(&self) -> BillingStatus {
        self.0.status
    }

    pub fn payment_id(&self) -> Option<BillingOperationId> {
        self.0.payment_id
    }

    pub fn amount(&self) -> Money {
        self.0.amount
    }

    pub fn currency(&self) -> &Currency {
        &self.0.currency
    }

    /// Create a pending charge for the full order total.
    pub fn payment(order: &Order) -> Self {
        Self::new(order, BillingKind::Payment, None)
    }

    /// Create a full refund linked to the original payment.
    pub fn refund(order: &Order, payment_id: BillingOperationId) -> Self {
        Self::new(order, BillingKind::Refund, Some(payment_id))
    }

    /// Bind the provider operation ID to the current order revision and amount.
    fn new(order: &Order, billing_kind: BillingKind, payment_id: Option<BillingOperationId>) -> Self {
        Self(BillingSnapshot {
            id: Uuid::now_v7().into(),
            order_id: order.id(),
            order_version: Some(order.version()),
            kind: billing_kind,
            status: BillingStatus::Pending,
            payment_id,
            amount: order.total(),
            currency: order.currency().to_owned(),
        })
    }
}

impl TryFrom<BillingSnapshot> for BillingOperation {
    type Error = OrderError;

    fn try_from(billing_snapshot: BillingSnapshot) -> Result<Self, Self::Error> {
        // Only refunds must reference an original payment.
        if (billing_snapshot.kind == BillingKind::Refund) != billing_snapshot.payment_id.is_some() {
            return Err(OrderError::InvalidSnapshot);
        }

        Ok(Self(billing_snapshot))
    }
}
