use service_telemetry::{LogFormat, LoggingConfig, OtelConfig, ServiceConfig, TelemetryConfig};

#[test]
fn facade_initializes_logging_without_starting_otlp() {
    let telemetry_config = TelemetryConfig {
        service: ServiceConfig {
            environment: "test".to_owned(),
            version: "0.1.0".to_owned(),
            availability_zone: Some("test-zone".to_owned()),
        },
        logging: LoggingConfig {
            level: "warn".to_owned(),
            format: LogFormat::Json,
            non_blocking: false,
            thread_fields: false,
            source_location: false,
        },
        otel: OtelConfig {
            enabled: false,
            endpoint: "not an OTLP endpoint".to_owned(),
            sample_ratio: 1.0,
        },
        #[cfg(feature = "metrics")]
        metrics: service_telemetry::metrics::MetricsConfig {
            metric_prefix: "fixture".to_owned(),
            process_metrics: false,
            runtime_metrics: false,
        },
    };

    assert!(telemetry_config.init_tracing("fixture-service").unwrap().is_none());
}
