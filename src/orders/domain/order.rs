use super::constants::ORDER_CURRENCY;
use super::{BillingKind, BillingOperation, BillingStatus, CustomerId, OrderError, OrderEventType, OrderId, OrderItem, OrderStatus};
use super::{Checkout, CheckoutTerms, Milestones};
use super::{Currency, Money, OrderVersion};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// An order with its current state and the line items recorded at checkout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OrderSnapshot {
    #[serde(flatten)]
    pub checkout: Checkout,
    #[serde(flatten)]
    pub milestones: Milestones,
    /// ID of the order.
    pub id: OrderId,
    /// ID of the customer who placed the order.
    pub customer_id: CustomerId,
    /// Current state in the order lifecycle.
    pub status: OrderStatus,
    /// Revision number that increases when the order state changes.
    pub version: OrderVersion,
    /// Three-letter currency code used for all amounts in the order.
    pub currency: Currency,
    /// Discounted line totals including tax and delivery, in minor units.
    pub total: Money,
    /// Line items recorded at checkout.
    pub items: Vec<OrderItem>,
    /// Order creation time in UTC, formatted as RFC 3339.
    pub created_at: DateTime<Utc>,
    /// Time of the most recent order update in UTC, formatted as RFC 3339.
    pub updated_at: DateTime<Utc>,
}

/// A validated snapshot. Only lifecycle operations may advance its revision.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "OrderSnapshot")]
pub struct Order(OrderSnapshot);

impl Order {
    pub(crate) fn snapshot(&self) -> &OrderSnapshot {
        &self.0
    }

    pub(crate) fn into_snapshot(self) -> OrderSnapshot {
        self.0
    }

    pub fn id(&self) -> OrderId {
        self.0.id
    }

    pub fn customer_id(&self) -> CustomerId {
        self.0.customer_id
    }

    pub fn status(&self) -> OrderStatus {
        self.0.status
    }

    pub fn version(&self) -> OrderVersion {
        self.0.version
    }

    pub fn currency(&self) -> &Currency {
        &self.0.currency
    }

    pub fn total(&self) -> Money {
        self.0.total
    }

    pub fn items(&self) -> &[OrderItem] {
        &self.0.items
    }

    pub fn created_at(&self) -> DateTime<Utc> {
        self.0.created_at
    }

    pub fn updated_at(&self) -> DateTime<Utc> {
        self.0.updated_at
    }

    /// Every purchase starts a new order, even when the customer and products match.
    pub(crate) fn create(customer_id: CustomerId, order_items: Vec<OrderItem>, terms: CheckoutTerms) -> Result<Self, OrderError> {
        let id = Uuid::now_v7().into();
        let checkout = Checkout::calculate(id, &order_items, terms)?;
        let total = checkout.total()?;

        let created_at = Utc::now();

        Ok(Self(OrderSnapshot {
            id,
            checkout,
            milestones: Milestones::default(),
            customer_id,
            status: OrderStatus::Created,
            version: OrderVersion::INITIAL,
            total,
            currency: Currency::usd(),
            items: order_items,
            created_at,
            updated_at: created_at,
        }))
    }

    /// Advance a newly created order to the state that permits payment.
    pub fn confirm(&mut self) -> Result<(), OrderError> {
        self.apply_status(self.status().confirm()?)
    }

    /// Mark a confirmed order as awaiting a payment outcome.
    pub fn request_payment(&mut self) -> Result<(), OrderError> {
        self.apply_status(self.status().request_payment()?)
    }

    /// Finish a paid order and prevent further cancellation.
    pub fn complete(&mut self) -> Result<(), OrderError> {
        self.apply_status(self.status().complete()?)
    }

    /// An already paid order stays pending until the refund settles.
    pub fn cancel(&mut self) -> Result<OrderEventType, OrderError> {
        let cancellation_event = self.status().cancel()?;

        self.apply_status(cancellation_event.expected_status())?;

        Ok(cancellation_event)
    }

    /// Verify that the pending operation still matches the order before submitting or settling it.
    pub(crate) fn validate_billing_operation(&self, billing_operation: &BillingOperation) -> Result<(), OrderError> {
        // Reject operations for another order or an earlier revision.
        if billing_operation.order_id() != self.id() || billing_operation.order_version() != Some(self.version()) {
            return Err(OrderError::StaleBillingOperation);
        }

        // Payments and refunds must cover the full order total in its original currency.
        if billing_operation.amount() != self.total() || billing_operation.currency() != self.currency() {
            return Err(OrderError::InvalidSnapshot);
        }

        let expected_billing_kind = match self.status() {
            OrderStatus::PaymentPending => BillingKind::Payment,
            OrderStatus::RefundPending => BillingKind::Refund,
            _ => return Err(OrderError::InvalidTransition),
        };

        // Only the pending operation expected by the current order state can be processed.
        if billing_operation.kind() != expected_billing_kind || billing_operation.status() != BillingStatus::Pending {
            return Err(OrderError::InvalidTransition);
        }

        Ok(())
    }

    /// Apply a final provider outcome and return the event for the resulting order state.
    pub fn settle_billing(&mut self, billing_operation: &BillingOperation, billing_status: BillingStatus) -> Result<OrderEventType, OrderError> {
        self.validate_billing_operation(billing_operation)?;

        let billing_settlement_event = self.status().settle(billing_operation.kind(), billing_status)?;

        self.apply_status(billing_settlement_event.expected_status())?;

        Ok(billing_settlement_event)
    }

    /// Advance the revision and update the timestamp with the new status.
    fn apply_status(&mut self, order_status: OrderStatus) -> Result<(), OrderError> {
        let next_version = self.version().next()?;

        let now = Utc::now();

        match (self.status(), order_status) {
            (OrderStatus::Created, OrderStatus::Confirmed) => self.0.milestones.confirmed_at = Some(now),
            (OrderStatus::PaymentPending, OrderStatus::Paid) => self.0.milestones.paid_at = Some(now),
            (OrderStatus::RefundPending, OrderStatus::Cancelled) => {
                self.0.milestones.refunded_at = Some(now);
                self.0.milestones.cancelled_at = Some(now);
            }
            (_, OrderStatus::Cancelled) => self.0.milestones.cancelled_at = Some(now),
            (_, OrderStatus::Completed) => self.0.milestones.completed_at = Some(now),
            _ => {}
        }

        self.0.status = order_status;
        self.0.version = next_version;
        self.0.updated_at = now;

        Ok(())
    }
}

impl TryFrom<OrderSnapshot> for Order {
    type Error = OrderError;

    /// Restore an order only after validating its stored snapshot.
    fn try_from(order_snapshot: OrderSnapshot) -> Result<Self, Self::Error> {
        // Reject lifecycle histories that cannot result from an order transition.
        if !order_snapshot.milestones.valid_for(order_snapshot.status) {
            return Err(OrderError::InvalidSnapshot);
        }

        // Recalculate the total using the prices and terms recorded at checkout.
        let checkout = &order_snapshot.checkout;
        let terms = CheckoutTerms {
            sales_channel: checkout.sales_channel,
            fulfillment_method: checkout.fulfillment_method,
            tax_rate_bps: checkout.tax_rate_bps,
            shipping: checkout.shipping,
        };

        if order_snapshot.currency.as_str() != ORDER_CURRENCY
            || *checkout != Checkout::calculate(order_snapshot.id, &order_snapshot.items, terms)?
            || order_snapshot.total != checkout.total()?
        {
            return Err(OrderError::InvalidSnapshot);
        }

        Ok(Self(order_snapshot))
    }
}
