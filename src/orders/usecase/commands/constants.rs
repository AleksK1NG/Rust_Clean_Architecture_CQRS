// Cancel order.
pub(super) const MISSING_SUCCESSFUL_PAYMENT: &str = "paid order has no successful payment";

// Create order.
pub(super) const INVALID_CUSTOMER_OR_ITEM_COUNT: &str = "customer_id and a bounded non-empty items list are required";
pub(crate) const INVALID_ORDER_QUANTITY_OR_DUPLICATE_PRODUCT: &str = "each product must occur once with a valid quantity";
