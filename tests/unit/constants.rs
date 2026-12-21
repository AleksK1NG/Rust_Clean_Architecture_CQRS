// App workers.
pub(crate) const CONFIG_FILE: &str = "config/config.yaml";
pub(crate) const SERVICE_SETTINGS_ERROR: &str = "service settings";
pub(crate) const WORKER_PANIC: &str = "failed worker";
pub(crate) const EXPECTED_WORKER_PANIC: &str = "panic must stop the service";
pub(crate) const PERMANENT_FAILURE: &str = "permanent failure";
pub(crate) const EXPECTED_WORKER_FAILURE: &str = "worker failure";

// Config.
pub(crate) const EXPECTED_ORDERS_INDEX: &str = "orders-v1";
pub(crate) const TEST_SECRET: &str = "super-secret";
pub(crate) const REDACTED_PASSWORD: &str = "password: \"***\"";
pub(crate) const MIGRATIONS_HOST_ENV: &str = "APP__DB__MIGRATIONS__HOST";
pub(crate) const MIGRATIONS_HOST: &str = "postgres-writer";
pub(crate) const CONNECTION_HOST_ENV: &str = "APP__DB__CONNECTION__HOST";
pub(crate) const CONNECTION_HOST: &str = "pooler";

// HTTP errors.
pub(crate) const EXPECTED_NOT_FOUND_CODE: &str = "not_found";
pub(crate) const COMMENT_NOT_FOUND: &str = "comment not found";
pub(crate) const REQUEST_ID_HEADER: &str = "x-request-id";
pub(crate) const ORDERS_PATH: &str = "/orders";
pub(crate) const CONTENT_TYPE_HEADER: &str = "content-type";
pub(crate) const JSON_CONTENT_TYPE: &str = "application/json";
pub(crate) const PATH_FIELD: &str = "path";
pub(crate) const ERROR_FIELD: &str = "error";
pub(crate) const CODE_FIELD: &str = "code";
pub(crate) const REQUEST_ID: &str = "0192f6a0-0000-7000-8000-000000000001";

// HTTP middleware.
pub(crate) const LOCK_LOGS_ERROR: &str = "logs";
pub(crate) const METRIC_PREFIX: &str = "orders";
pub(crate) const CREATE_METRICS_ERROR: &str = "metrics";
pub(crate) const LOAD_SETTINGS_ERROR: &str = "settings";
pub(crate) const SLOW_PATH: &str = "/slow";
pub(crate) const REQUEST_ERROR: &str = "request";
pub(crate) const RESPONSE_ERROR: &str = "response";
pub(crate) const ENCODE_METRICS_ERROR: &str = "metrics";
pub(crate) const METRICS_TEXT_ERROR: &str = "text";
pub(crate) const LOG_TEXT_ERROR: &str = "log text";
pub(crate) const REQUEST_LOG_MESSAGE: &str = "http request";

// Kafka retry and logging.
pub(crate) const PID_FACILITY: &str = "GETPID";
pub(crate) const INVALID_PID_MESSAGE: &str = "Acquired invalid PID: ignoring";
pub(crate) const OTHER_FACILITY: &str = "OTHER";
pub(crate) const RETRY_ERROR: &str = "retry";
pub(crate) const RETRY_SUCCESS_ERROR: &str = "retry succeeds";
pub(crate) const SHUTDOWN_ERROR: &str = "shutdown";
pub(crate) const ENQUEUE_ERROR: &str = "enqueue";
pub(crate) const PID_RETRY_MESSAGE: &str =
    "[thrd:main]: Failed to acquire idempotence PID from broker localhost:19092/1: Broker: Coordinator load in progress: retrying";

// Billing operation.
pub(crate) const PAY_ERROR: &str = "pay";
pub(crate) const REQUEST_REFUND_ERROR: &str = "request refund";
pub(crate) const SERIALIZE_BILLING_ERROR: &str = "serialize";
pub(crate) const ID_FIELD: &str = "id";
pub(crate) const ORDER_ID_FIELD: &str = "order_id";
pub(crate) const KIND_FIELD: &str = "kind";
pub(crate) const PAYMENT_KIND: &str = "payment";
pub(crate) const STATUS_FIELD: &str = "status";
pub(crate) const PENDING_STATUS: &str = "pending";
pub(crate) const PAYMENT_ID_FIELD: &str = "payment_id";
pub(crate) const REFUND_KIND: &str = "refund";
pub(crate) const DECLINE_ERROR: &str = "decline";
pub(crate) const RETRY_BILLING_ERROR: &str = "retry";
pub(crate) const SETTLE_RETRY_ERROR: &str = "settle retry";
pub(crate) const REFUND_ERROR: &str = "refund";
pub(crate) const OTHER_CURRENCY: &str = "EUR";
pub(crate) const RESTORE_BILLING_ERROR: &str = "restore operation";

// Cancellation.
pub(crate) const CANCEL_ERROR: &str = "cancel";
pub(crate) const CANCELLED_EVENT: &str = "order.cancelled";
pub(crate) const DECLINE_PAYMENT_ERROR: &str = "decline payment";
pub(crate) const PAYMENT_DECLINED_EVENT: &str = "order.payment_declined";
pub(crate) const RETRY_PAYMENT_ERROR: &str = "retry payment";
pub(crate) const DECLINE_REFUND_ERROR: &str = "decline refund";
pub(crate) const REFUND_DECLINED_EVENT: &str = "order.refund_declined";
pub(crate) const COMPLETE_ERROR: &str = "complete";

// Catalog client.
pub(crate) const PRODUCT_SKU: &str = "MBP";
pub(crate) const PRODUCT_NAME: &str = "MacBook Pro";
pub(crate) const USD_CURRENCY: &str = "USD";
pub(crate) const CATALOG_SERVICE: &str = "catalog";

// Create order.
pub(crate) const NORMALIZE_ERROR: &str = "normalize";

// Order factory.
pub(crate) const ITEM_SKU: &str = "SKU";
pub(crate) const ITEM_NAME: &str = "Laptop";
pub(crate) const CREATE_ORDER_ERROR: &str = "create order";
pub(crate) const CONFIRM_ORDER_ERROR: &str = "confirm";
pub(crate) const REQUEST_PAYMENT_ERROR: &str = "request payment";

// Order.
pub(crate) const SNAPSHOT_ERROR: &str = "snapshot";
pub(crate) const RESTORE_ORDER_ERROR: &str = "restore";
pub(crate) const SERIALIZE_ORDER_ERROR: &str = "serialize";
pub(crate) const ITEMS_FIELD: &str = "items";
pub(crate) const PRICE_FIELD: &str = "unit_price";
pub(crate) const CONFIRMED_STATUS: &str = "confirmed";
pub(crate) const CREATE_ANOTHER_ORDER_ERROR: &str = "create another order";

// Search orders.
pub(crate) const PADDED_SEARCH_QUERY: &str = " MacBook Pro ";
pub(crate) const VALID_FILTER_ERROR: &str = "valid filter";
pub(crate) const SEARCH_QUERY: &str = "MacBook Pro";
pub(crate) const BLANK_QUERY: &str = " ";
pub(crate) const QUERY_CHARACTER: &str = "x";
pub(crate) const INCLUSIVE_LIMIT_ERROR: &str = "inclusive limit";
