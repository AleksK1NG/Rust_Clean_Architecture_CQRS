// Startup.
pub(super) const CONFIG_ARGUMENT: &str = "--config";
pub(super) const START_BINARY_ERROR: &str = "start the orders_service binary";
pub(super) const CONFIG_FAILURE_MESSAGE: &str = "failed to load config";
pub(super) const MISSING_CONFIG_PATH_ERROR: &str = "get the test configuration path";
pub(super) const NON_BLOCKING_ENV: &str = "APP__LOGGING__NON_BLOCKING";
pub(super) const ENV_TRUE: &str = "true";
pub(super) const OTEL_ENABLED_ENV: &str = "APP__OTEL__ENABLED";
pub(super) const ENV_FALSE: &str = "false";
pub(super) const MIGRATIONS_HOST_ENV: &str = "APP__DB__MIGRATIONS__HOST";
pub(super) const LOOPBACK_HOST: &str = "127.0.0.1";
pub(super) const MIGRATIONS_PORT_ENV: &str = "APP__DB__MIGRATIONS__PORT";
pub(super) const UNAVAILABLE_PORT: &str = "1";
pub(super) const START_WITH_INVALID_DB_ERROR: &str = "start service with unavailable migration database";
pub(super) const SERVICE_FAILURE_MESSAGE: &str = "service failed";
