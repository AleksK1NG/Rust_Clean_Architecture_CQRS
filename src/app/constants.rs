// Dependencies.
pub(super) const REGISTER_PROCESS_METRICS_ERROR: &str = "register process metrics";
pub(super) const REGISTER_RUNTIME_METRICS_ERROR: &str = "register tokio runtime metrics";
pub(super) const REGISTER_HTTP_METRICS_ERROR: &str = "register http metrics";
pub(super) const REGISTER_POOL_METRICS_ERROR: &str = "register database pool metrics";
pub(super) const CREATE_SEARCH_INDEX_ERROR: &str = "create orders search index";
pub(super) const REGISTER_BUILD_METRIC_ERROR: &str = "register build info metric";

// HTTP panic handler.
pub(super) const UNKNOWN_PANIC: &str = "unknown panic";

// Worker supervision.
pub(super) const NO_ACTIVE_WORKERS_ERROR: &str = "no active workers";
pub(super) const HTTP_SERVER_ERROR: &str = "HTTP server failed";
pub(super) const OUTBOX_PUBLISHER_NAME: &str = "outbox publisher";
pub(super) const OUTBOX_CLEANUP_NAME: &str = "outbox cleanup";
pub(super) const ORDER_CONSUMER_NAME: &str = "order events consumer";
pub(super) const BILLING_WORKER_NAME: &str = "billing worker";
