//! Service settings from YAML with environment overrides such as `APP__SECTION__KEY`.

mod constants;

use self::constants::{
    CONFIG_ARGUMENT, CONFIG_PATH_ENV, CONFLICTING_SEARCH_CREDENTIALS, DB_CONNECTION_KEY, DB_MIGRATIONS_KEY, DEFAULT_CONFIG_PATH, DUPLICATE_CONSUMER_GROUPS,
    DUPLICATE_KAFKA_TOPICS, ELASTICSEARCH_REQUEST_TIMEOUT_MS_KEY, ENV_LIST_SEPARATOR, ENV_PREFIX, ENV_SEPARATOR, HTTP_REQUEST_TIMEOUT_MS_KEY,
    INCOMPLETE_SEARCH_CREDENTIALS, INVALID_KAFKA_MESSAGE_TIMEOUT, INVALID_ORDERS_SETTINGS, INVALID_OUTBOX_BATCH_SIZE, INVALID_RETRY_ATTEMPTS,
    INVALID_RETRY_BACKOFF, KAFKA_FLUSH_TIMEOUT_MS_KEY, KAFKA_MESSAGE_TIMEOUT_MS_KEY, KAFKA_RETRY_BACKOFF_INITIAL_MS_KEY, KAFKA_RETRY_BACKOFF_MAX_MS_KEY,
    MISSING_SEARCH_SETTINGS, OUTBOX_CLEANUP_INTERVAL_MS_KEY, OUTBOX_POLL_INTERVAL_MS_KEY, OUTBOX_PUBLISH_TIMEOUT_MS_KEY, REDACTED_SECRET, SEARCH_URLS_KEY,
    SERVICE_GRACEFUL_SHUTDOWN_TIMEOUT_MS_KEY,
};
use std::fmt;
use std::net::SocketAddr;
use std::num::NonZeroU64;
use std::time::Duration;

use anyhow::{Context, bail};
use pg_pool::PostgresConfig;
use serde::Deserialize;
use service_telemetry::{LoggingConfig, OtelConfig, ServiceConfig as TelemetryServiceConfig};
use tracing_subscriber::EnvFilter;

/// Validated service configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    pub service: ServiceConfig,
    pub http: HttpConfig,
    pub db: DbConfig,
    pub logging: LoggingConfig,
    pub otel: OtelConfig,
    pub outbox: OutboxConfig,
    pub kafka: KafkaConfig,
    pub orders: crate::orders::settings::OrdersSettings,
    pub elasticsearch: ElasticsearchConfig,
}

/// General service parameters.
#[derive(Debug, Clone, Deserialize)]
pub struct ServiceConfig {
    pub environment: String,
    pub graceful_shutdown_timeout_ms: u64,
    /// Time for Kubernetes to remove this pod from endpoints while `/ready` returns 503.
    #[serde(default)]
    pub shutdown_drain_delay_ms: u64,
}

impl ServiceConfig {
    /// Configures trace resource identity with the service build version.
    pub fn telemetry_config(&self) -> TelemetryServiceConfig {
        TelemetryServiceConfig {
            environment: self.environment.clone(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            availability_zone: None,
        }
    }

    /// Maximum drain time for HTTP requests and, separately, for background tasks.
    pub fn graceful_shutdown_timeout(&self) -> Duration {
        Duration::from_millis(self.graceful_shutdown_timeout_ms)
    }

    /// Delay between failing readiness and stopping the HTTP listener.
    pub fn shutdown_drain_delay(&self) -> Duration {
        Duration::from_millis(self.shutdown_drain_delay_ms)
    }
}

/// HTTP server settings.
#[derive(Debug, Clone, Deserialize)]
pub struct HttpConfig {
    pub addr: SocketAddr,
    pub request_timeout_ms: u64,
    pub log_ignore_paths: Vec<String>,
}

impl HttpConfig {
    /// Time budget for one HTTP request.
    pub fn request_timeout(&self) -> Duration {
        Duration::from_millis(self.request_timeout_ms)
    }
}

/// Application pool, migration session and readiness settings.
#[derive(Debug, Clone, Deserialize)]
pub struct DbConfig {
    pub connection: PostgresConfig,
    pub readiness_timeout_ms: NonZeroU64,
    pub migrations: PostgresConfig,
}

/// Polling, publishing and cleanup settings for the outbox relay.
#[derive(Debug, Clone, Deserialize)]
pub struct OutboxConfig {
    pub poll_interval_ms: u64,
    pub batch_size: u32,
    pub publish_timeout_ms: u64,
    pub cleanup_interval_ms: u64,
    pub retention_hours: u64,
    pub cleanup_batch_size: u32,
}

impl OutboxConfig {
    /// Polling interval after a partial or empty batch.
    pub fn poll_interval(&self) -> Duration {
        Duration::from_millis(self.poll_interval_ms)
    }

    /// Time allowed to publish one batch.
    pub fn publish_timeout(&self) -> Duration {
        Duration::from_millis(self.publish_timeout_ms)
    }

    /// How often to remove processed events.
    pub fn cleanup_interval(&self) -> Duration {
        Duration::from_millis(self.cleanup_interval_ms)
    }

    /// How long to retain processed events.
    pub fn retention(&self) -> Duration {
        Duration::from_secs(self.retention_hours * 3600)
    }
}

/// Kafka options: an outbox event producer and a consumer reading the same topic.
#[derive(Debug, Clone, Deserialize)]
pub struct KafkaConfig {
    /// Comma-separated broker addresses (`bootstrap.servers`).
    pub brokers: String,
    pub client_id: String,
    pub topic: String,
    /// Partitions per topic when creating the main, retry and dead-letter topics.
    pub topic_partitions: i32,
    /// Replication factor for each topic, limited by the number of brokers.
    pub topic_replication_factor: i32,
    /// Total delivery timeout for one record, including producer retries.
    pub message_timeout_ms: u64,
    pub flush_timeout_ms: u64,
    /// The consumer group indexes events from `topic` to Elasticsearch (`group.id`).
    pub consumer_group_id: String,
    /// Where to read if the group does not have a registered offset (`earliest` / `latest`).
    pub auto_offset_reset: String,
    /// Destination for events that failed indexing.
    pub retry_topic: String,
    /// Separate group for the retry topic.
    pub retry_consumer_group_id: String,
    /// Destination for malformed records and events that exhausted their retries.
    pub dlq_topic: String,
    /// Initial retry delay. The delay doubles up to `retry_backoff_max_ms` before jitter.
    pub retry_backoff_initial_ms: u64,
    pub retry_backoff_max_ms: u64,
    /// Maximum indexing retries before forwarding a record to the dead-letter topic.
    pub retry_max_attempts: u32,
}

impl KafkaConfig {
    /// Time allowed to flush buffered messages on shutdown.
    pub fn flush_timeout(&self) -> Duration {
        Duration::from_millis(self.flush_timeout_ms)
    }

    /// Initial delay before retrying a failed record.
    pub fn retry_backoff_initial(&self) -> Duration {
        Duration::from_millis(self.retry_backoff_initial_ms)
    }

    /// Upper bound on the retry delay.
    pub fn retry_backoff_max(&self) -> Duration {
        Duration::from_millis(self.retry_backoff_max_ms)
    }
}

/// Optional Elasticsearch settings for order search.
#[derive(Clone, Deserialize)]
pub struct ElasticsearchConfig {
    pub enabled: bool,
    pub orders_index: String,
    /// Node addresses, such as `http://localhost:19200`. Multiple requests go round-robin.
    pub urls: Vec<String>,
    /// Timeout of one request to Elasticsearch.
    pub request_timeout_ms: u64,
    /// Basic authentication username. Requires `password`.
    #[serde(default)]
    pub username: Option<String>,
    /// Basic authentication password.
    #[serde(default)]
    pub password: Option<String>,
    /// Encoded API key for deployments that use API key authentication.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Optional PEM file containing the CA certificate for HTTPS.
    #[serde(default)]
    pub ca_cert_path: Option<String>,
    /// Override the primary shard count in the index definition at creation time.
    #[serde(default)]
    pub number_of_shards: Option<u32>,
    /// Override the replica count in the index definition at creation time.
    #[serde(default)]
    pub number_of_replicas: Option<u32>,
}

impl fmt::Debug for ElasticsearchConfig {
    /// Secrets are masked so that the config can be safely logged.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ElasticsearchConfig")
            .field("urls", &self.urls)
            .field("enabled", &self.enabled)
            .field("orders_index", &self.orders_index)
            .field("request_timeout_ms", &self.request_timeout_ms)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| REDACTED_SECRET))
            .field("api_key", &self.api_key.as_ref().map(|_| REDACTED_SECRET))
            .field("ca_cert_path", &self.ca_cert_path)
            .field("number_of_shards", &self.number_of_shards)
            .field("number_of_replicas", &self.number_of_replicas)
            .finish()
    }
}

impl AppConfig {
    /// Checks for values that serde cannot verify by itself.
    ///
    /// # Errors
    /// A required value is missing, out of range or incompatible with another setting.
    pub fn validate(&self) -> anyhow::Result<()> {
        let positive_durations = [
            (SERVICE_GRACEFUL_SHUTDOWN_TIMEOUT_MS_KEY, self.service.graceful_shutdown_timeout_ms),
            (HTTP_REQUEST_TIMEOUT_MS_KEY, self.http.request_timeout_ms),
            (OUTBOX_POLL_INTERVAL_MS_KEY, self.outbox.poll_interval_ms),
            (OUTBOX_PUBLISH_TIMEOUT_MS_KEY, self.outbox.publish_timeout_ms),
            (OUTBOX_CLEANUP_INTERVAL_MS_KEY, self.outbox.cleanup_interval_ms),
            (KAFKA_MESSAGE_TIMEOUT_MS_KEY, self.kafka.message_timeout_ms),
            (KAFKA_FLUSH_TIMEOUT_MS_KEY, self.kafka.flush_timeout_ms),
            (KAFKA_RETRY_BACKOFF_INITIAL_MS_KEY, self.kafka.retry_backoff_initial_ms),
            (KAFKA_RETRY_BACKOFF_MAX_MS_KEY, self.kafka.retry_backoff_max_ms),
            (ELASTICSEARCH_REQUEST_TIMEOUT_MS_KEY, self.elasticsearch.request_timeout_ms),
        ];

        if let Some((setting_name, _)) = positive_durations.iter().find(|(_, duration_ms)| *duration_ms == 0) {
            bail!("{setting_name} must be > 0");
        }

        // Both publication and cleanup must be able to process at least one event per batch.
        if self.outbox.batch_size == 0 || self.outbox.cleanup_batch_size == 0 {
            bail!(INVALID_OUTBOX_BATCH_SIZE);
        }

        // Give the producer time to report delivery failures before the relay times out.
        if self.kafka.message_timeout_ms >= self.outbox.publish_timeout_ms {
            bail!(INVALID_KAFKA_MESSAGE_TIMEOUT);
        }

        if self.kafka.retry_backoff_initial_ms > self.kafka.retry_backoff_max_ms {
            bail!(INVALID_RETRY_BACKOFF);
        }

        if self.kafka.retry_max_attempts == 0 {
            bail!(INVALID_RETRY_ATTEMPTS);
        }

        // Use distinct topics to avoid retry loops and separate groups for independent consumption.
        if self.kafka.topic == self.kafka.retry_topic || self.kafka.topic == self.kafka.dlq_topic || self.kafka.retry_topic == self.kafka.dlq_topic {
            bail!(DUPLICATE_KAFKA_TOPICS);
        }

        if self.kafka.consumer_group_id == self.kafka.retry_consumer_group_id {
            bail!(DUPLICATE_CONSUMER_GROUPS);
        }

        self.db.connection.validate(DB_CONNECTION_KEY)?;

        self.db.migrations.validate(DB_MIGRATIONS_KEY)?;

        // Enabled search requires at least one endpoint and a nonblank order index.
        if self.elasticsearch.enabled && (self.elasticsearch.urls.is_empty() || self.elasticsearch.orders_index.trim().is_empty()) {
            bail!(MISSING_SEARCH_SETTINGS);
        }

        // Basic authentication requires both credentials or neither.
        if self.elasticsearch.username.is_some() != self.elasticsearch.password.is_some() {
            bail!(INCOMPLETE_SEARCH_CREDENTIALS);
        }

        // Choose only one authentication method for Elasticsearch.
        if self.elasticsearch.api_key.is_some() && self.elasticsearch.username.is_some() {
            bail!(CONFLICTING_SEARCH_CREDENTIALS);
        }

        if !(0.0..=1.0).contains(&self.otel.sample_ratio) {
            bail!("otel.sample_ratio must be in [0, 1], got {}", self.otel.sample_ratio);
        }

        EnvFilter::try_new(&self.logging.level).with_context(|| format!("logging.level is invalid: {}", self.logging.level))?;

        self.orders.validate().context(INVALID_ORDERS_SETTINGS)?;

        Ok(())
    }
}

/// Resolve the path from `--config`, then `CONFIG_PATH`, then `./config/config.yaml`.
/// Apply environment overrides before validation.
///
/// # Errors
/// Reading, deserializing or validating the configuration failed.
pub fn load_config() -> anyhow::Result<AppConfig> {
    let config_path = std::env::args()
        .skip_while(|argument| argument != CONFIG_ARGUMENT)
        .nth(1)
        .or_else(|| std::env::var(CONFIG_PATH_ENV).ok())
        .unwrap_or_else(|| DEFAULT_CONFIG_PATH.to_owned());

    load_config_from(&config_path)
}

/// Loads and validates a configuration file with environment overrides.
///
/// # Errors
/// See [`load_config`].
pub fn load_config_from(config_path: &str) -> anyhow::Result<AppConfig> {
    let raw_config = config::Config::builder()
        .add_source(config::File::with_name(config_path))
        .add_source(build_environment_source())
        .build()
        .with_context(|| format!("failed to read config from {config_path}"))?;

    let app_config: AppConfig = raw_config.try_deserialize().with_context(|| format!("failed to parse config from {config_path}"))?;

    app_config.validate()?;

    Ok(app_config)
}

/// Builds the environment source. Elasticsearch URLs use comma-separated values.
fn build_environment_source() -> config::Environment {
    config::Environment::with_prefix(ENV_PREFIX)
        .prefix_separator(ENV_SEPARATOR)
        .separator(ENV_SEPARATOR)
        .try_parsing(true)
        .list_separator(ENV_LIST_SEPARATOR)
        .with_list_parse_key(SEARCH_URLS_KEY)
}

#[cfg(test)]
#[path = "../tests/unit/config.rs"]
mod tests;
