// Errors.
pub(super) const VALIDATION_ERROR_CODE: &str = "validation_error";
pub(super) const INVALID_TRANSITION_CODE: &str = "invalid_transition";
pub(super) const PRODUCT_UNAVAILABLE_CODE: &str = "product_unavailable";
pub(super) const DEPENDENCY_UNAVAILABLE_CODE: &str = "dependency_unavailable";

// Requests.
pub(super) const NONEMPTY_COMMAND_BODY_ERROR: &str = "order commands do not accept a request body";

pub(super) const PAGE_NUMBER_ON_CURSOR_SEARCH: &str = "use /search/page for page numbers";
pub(super) const CURSOR_ON_PAGED_SEARCH: &str = "use /search for cursors";

// Routes.
pub(super) const CONFIRM_ORDER_PATH: &str = "/api/v1/orders/{order_id}/confirm";
pub(super) const PAY_ORDER_PATH: &str = "/api/v1/orders/{order_id}/pay";
pub(super) const CANCEL_ORDER_PATH: &str = "/api/v1/orders/{order_id}/cancel";
pub(super) const COMPLETE_ORDER_PATH: &str = "/api/v1/orders/{order_id}/complete";
pub(super) const ORDER_PATH: &str = "/api/v1/orders/{order_id}";
pub(super) const BILLING_OPERATION_PATH: &str = "/api/v1/orders/{order_id}/operations/{operation_id}";
pub(super) const ORDERS_PATH: &str = "/api/v1/orders";
pub(crate) const ORDERS_SEARCH_PAGE_PATH: &str = "/api/v1/orders/search/page";
pub(crate) const ORDERS_SEARCH_PATH: &str = "/api/v1/orders/search";
