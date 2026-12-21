// Billing operation.
pub(super) const PAYMENT_KIND: &str = "payment";
pub(super) const REFUND_KIND: &str = "refund";
pub(super) const PENDING_BILLING_STATUS: &str = "pending";
pub(super) const SUCCEEDED_BILLING_STATUS: &str = "succeeded";
pub(super) const DECLINED_BILLING_STATUS: &str = "declined";

// Order status.
pub(super) const CREATED_STATUS: &str = "created";
pub(super) const CONFIRMED_STATUS: &str = "confirmed";
pub(super) const PAYMENT_PENDING_STATUS: &str = "payment_pending";
pub(super) const PAID_STATUS: &str = "paid";
pub(super) const REFUND_PENDING_STATUS: &str = "refund_pending";
pub(super) const CANCELLED_STATUS: &str = "cancelled";
pub(super) const COMPLETED_STATUS: &str = "completed";

// Events.
pub(super) const CREATED_EVENT: &str = "order.created";
pub(super) const CONFIRMED_EVENT: &str = "order.confirmed";
pub(super) const PAYMENT_REQUESTED_EVENT: &str = "order.payment_requested";
pub(super) const PAID_EVENT: &str = "order.paid";
pub(super) const PAYMENT_DECLINED_EVENT: &str = "order.payment_declined";
pub(super) const REFUND_REQUESTED_EVENT: &str = "order.refund_requested";
pub(super) const REFUND_DECLINED_EVENT: &str = "order.refund_declined";
pub(super) const CANCELLED_EVENT: &str = "order.cancelled";
pub(super) const COMPLETED_EVENT: &str = "order.completed";

// Errors.
pub(super) const INVALID_TRANSITION_MESSAGE: &str = "order status does not allow this command";
pub(super) const STALE_BILLING_OPERATION_MESSAGE: &str = "billing operation does not match the current order revision";
pub(super) const PRODUCT_UNAVAILABLE_MESSAGE: &str = "one or more products are unavailable";
pub(super) const TOTAL_OVERFLOW_MESSAGE: &str = "order total exceeds the supported range";
pub(super) const VERSION_OVERFLOW_MESSAGE: &str = "order version overflow";
pub(super) const INVALID_SNAPSHOT_MESSAGE: &str = "invalid order snapshot";

// Order.
pub(crate) const ORDER_CURRENCY: &str = "USD";
