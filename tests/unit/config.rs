use crate::test_constants::{
    CONNECTION_HOST, CONNECTION_HOST_ENV, EXPECTED_ORDERS_INDEX, MIGRATIONS_HOST, MIGRATIONS_HOST_ENV, REDACTED_PASSWORD, TEST_SECRET,
};
use service_telemetry::LogFormat;

use super::*;

/// Configured from the repository, the path does not depend on the current test directory.
fn load_repository_config() -> AppConfig {
    load_config_from(concat!(env!("CARGO_MANIFEST_DIR"), "/config/config.yaml")).unwrap()
}

#[test]
fn repository_config_is_valid() {
    let app_config = load_repository_config();

    assert_eq!(app_config.logging.format, LogFormat::Json);
    assert_eq!(app_config.http.request_timeout(), Duration::from_secs(10));
    assert_eq!(app_config.db.connection.port, 16432);
    assert!((app_config.otel.sample_ratio - 0.1).abs() < f64::EPSILON);

    assert!(app_config.logging.thread_fields && app_config.logging.source_location);

    assert!(app_config.otel.enabled);
    assert!(app_config.elasticsearch.enabled);
    assert_eq!(app_config.elasticsearch.orders_index, EXPECTED_ORDERS_INDEX);

    assert!(app_config.orders.billing_lock_ms.get() > app_config.orders.billing.timeout_ms.get() * 2);
}

#[test]
fn validate_rejects_out_of_range_values() {
    let mut invalid_sample_ratio_config = load_repository_config();
    invalid_sample_ratio_config.otel.sample_ratio = 1.5;

    assert!(invalid_sample_ratio_config.validate().is_err());

    let mut empty_pool_config = load_repository_config();
    empty_pool_config.db.connection.max_connections = 0;

    assert!(empty_pool_config.validate().is_err());

    let mut zero_timeout_config = load_repository_config();
    zero_timeout_config.http.request_timeout_ms = 0;

    assert!(zero_timeout_config.validate().is_err());

    let mut long_kafka_timeout_config = load_repository_config();
    long_kafka_timeout_config.kafka.message_timeout_ms = long_kafka_timeout_config.outbox.publish_timeout_ms;

    assert!(long_kafka_timeout_config.validate().is_err());

    let mut zero_retry_attempts_config = load_repository_config();
    zero_retry_attempts_config.kafka.retry_max_attempts = 0;

    assert!(zero_retry_attempts_config.validate().is_err());

    let mut unsafe_billing_lock_config = load_repository_config();
    unsafe_billing_lock_config.orders.billing_lock_ms = unsafe_billing_lock_config.orders.billing.timeout_ms;

    assert!(unsafe_billing_lock_config.validate().is_err());

    let mut missing_search_urls_config = load_repository_config();
    missing_search_urls_config.elasticsearch.enabled = true;
    missing_search_urls_config.elasticsearch.urls.clear();

    assert!(missing_search_urls_config.validate().is_err());
}

#[test]
fn password_is_masked_in_debug() {
    let mut primary_connection = load_repository_config().db.connection;
    primary_connection.password = TEST_SECRET.to_owned();

    let debug_output = format!("{primary_connection:?}");

    assert!(!debug_output.contains(TEST_SECRET));
    assert!(debug_output.contains(REDACTED_PASSWORD));
}

#[test]
fn database_connections_can_be_overridden_by_environment() {
    let environment_source = [
        (MIGRATIONS_HOST_ENV.to_owned(), MIGRATIONS_HOST.to_owned()),
        (CONNECTION_HOST_ENV.to_owned(), CONNECTION_HOST.to_owned()),
    ]
    .into_iter()
    .collect();
    let app_config: AppConfig = config::Config::builder()
        .add_source(config::File::from(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/config/config.yaml"
        ))))
        .add_source(build_environment_source().source(Some(environment_source)))
        .build()
        .unwrap()
        .try_deserialize()
        .unwrap();

    app_config.validate().unwrap();
    assert_eq!(app_config.db.migrations.host, MIGRATIONS_HOST);
    assert_eq!(app_config.db.connection.host, CONNECTION_HOST);
}
