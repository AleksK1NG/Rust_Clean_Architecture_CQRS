//! Service Constants for Infrastructure Crates.

/// Service name in Traces and `pg_stat_activity`.
pub const SERVICE_NAME: &str = "orders-service";

/// The prefix of total rates is `orders_http_*`, `orders_db_pool_*`.
pub const METRIC_PREFIX: &str = "orders";

/// A metric with a build version.
pub const BUILD_INFO_METRIC: &str = "orders_build_info";

// Service endpoints shared by the router and metrics middleware.
pub(crate) const METRICS_PATH: &str = "/metrics";
pub(crate) const LIVE_PATH: &str = "/live";
pub(crate) const READY_PATH: &str = "/ready";
pub(crate) const SWAGGER_UI_PATH: &str = "/swagger-ui";
pub(crate) const OPENAPI_JSON_PATH: &str = "/api-docs/openapi.json";

/// Service routes excluded from HTTP metrics.
pub(super) const HTTP_METRICS_IGNORED_ROUTES: &[&str] = &[METRICS_PATH, LIVE_PATH, READY_PATH, SWAGGER_UI_PATH, "/swagger-ui/{*rest}", OPENAPI_JSON_PATH];

// HTTP errors.
pub(super) const INTERNAL_ERROR_CODE: &str = "internal_error";
pub(super) const INTERNAL_ERROR_MESSAGE: &str = "internal server error";
pub(crate) const NOT_FOUND_CODE: &str = "not_found";
pub(super) const METHOD_NOT_ALLOWED_CODE: &str = "method_not_allowed";
pub(super) const DEADLINE_EXCEEDED_CODE: &str = "deadline_exceeded";
pub(super) const HTTP_ERROR_CODE: &str = "http_error";
pub(super) const UNKNOWN_ERROR_MESSAGE: &str = "unknown error";
pub(super) const INVALID_JSON_CODE: &str = "invalid_json";
pub(super) const INVALID_PATH_CODE: &str = "invalid_path";
pub(super) const INVALID_QUERY_CODE: &str = "invalid_query";

// Middleware.
pub(super) const DEADLINE_EXCEEDED_MESSAGE: &str = "request deadline exceeded";
pub(super) const REQUEST_CANCELLED_CODE: &str = "request_cancelled";
pub(super) const REQUEST_CANCELLED_MESSAGE: &str = "request cancelled";

// Metrics.
pub(super) const PROMETHEUS_TEXT_FORMAT: &str = "text/plain; version=0.0.4";
