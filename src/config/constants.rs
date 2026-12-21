// Configuration keys that require positive durations.
pub(super) const SERVICE_GRACEFUL_SHUTDOWN_TIMEOUT_MS_KEY: &str = "service.graceful_shutdown_timeout_ms";
pub(super) const HTTP_REQUEST_TIMEOUT_MS_KEY: &str = "http.request_timeout_ms";
pub(super) const OUTBOX_POLL_INTERVAL_MS_KEY: &str = "outbox.poll_interval_ms";
pub(super) const OUTBOX_PUBLISH_TIMEOUT_MS_KEY: &str = "outbox.publish_timeout_ms";
pub(super) const OUTBOX_CLEANUP_INTERVAL_MS_KEY: &str = "outbox.cleanup_interval_ms";
pub(super) const KAFKA_MESSAGE_TIMEOUT_MS_KEY: &str = "kafka.message_timeout_ms";
pub(super) const KAFKA_FLUSH_TIMEOUT_MS_KEY: &str = "kafka.flush_timeout_ms";
pub(super) const KAFKA_RETRY_BACKOFF_INITIAL_MS_KEY: &str = "kafka.retry_backoff_initial_ms";
pub(super) const KAFKA_RETRY_BACKOFF_MAX_MS_KEY: &str = "kafka.retry_backoff_max_ms";
pub(super) const ELASTICSEARCH_REQUEST_TIMEOUT_MS_KEY: &str = "elasticsearch.request_timeout_ms";

// Configuration validation errors.
pub(super) const INVALID_OUTBOX_BATCH_SIZE: &str = "outbox.batch_size and outbox.cleanup_batch_size must be > 0";
pub(super) const INVALID_KAFKA_MESSAGE_TIMEOUT: &str = "kafka.message_timeout_ms must be < outbox.publish_timeout_ms";
pub(super) const INVALID_RETRY_BACKOFF: &str = "kafka.retry_backoff_initial_ms must be <= kafka.retry_backoff_max_ms";
pub(super) const INVALID_RETRY_ATTEMPTS: &str = "kafka.retry_max_attempts must be > 0";
pub(super) const DUPLICATE_KAFKA_TOPICS: &str = "kafka.topic, kafka.retry_topic and kafka.dlq_topic must be different";
pub(super) const DUPLICATE_CONSUMER_GROUPS: &str = "kafka.consumer_group_id and kafka.retry_consumer_group_id must be different";

// Database sections.
pub(super) const DB_CONNECTION_KEY: &str = "db.connection";
pub(super) const DB_MIGRATIONS_KEY: &str = "db.migrations";

// Search and order validation errors.
pub(super) const MISSING_SEARCH_SETTINGS: &str = "elasticsearch.urls and elasticsearch.orders_index must be set when search is enabled";
pub(super) const INCOMPLETE_SEARCH_CREDENTIALS: &str = "elasticsearch.username and elasticsearch.password must be set together";
pub(super) const CONFLICTING_SEARCH_CREDENTIALS: &str = "elasticsearch.api_key and elasticsearch.username/password are mutually exclusive";
pub(super) const INVALID_ORDERS_SETTINGS: &str = "orders configuration is invalid";

// Configuration loading.
pub(super) const CONFIG_ARGUMENT: &str = "--config";
pub(super) const CONFIG_PATH_ENV: &str = "CONFIG_PATH";
pub(super) const SEARCH_URLS_KEY: &str = "elasticsearch.urls";
pub(super) const REDACTED_SECRET: &str = "***";
pub(super) const DEFAULT_CONFIG_PATH: &str = "./config/config.yaml";
pub(super) const ENV_PREFIX: &str = "APP";
pub(super) const ENV_SEPARATOR: &str = "__";
pub(super) const ENV_LIST_SEPARATOR: &str = ",";
