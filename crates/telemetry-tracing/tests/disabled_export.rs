use telemetry_tracing::observability::{init_telemetry, init_telemetry_with_guard};
use telemetry_tracing::{LogFormat, LoggingConfig, OtelConfig, ServiceConfig};

#[test]
fn guard_accepts_non_blocking_logs_with_export_disabled() {
    let otel_config = OtelConfig {
        enabled: false,
        endpoint: "invalid for an enabled exporter".to_owned(),
        sample_ratio: 0.0,
    };
    let mut logging_config = LoggingConfig {
        level: "[invalid".to_owned(),
        format: LogFormat::Text,
        non_blocking: false,
        thread_fields: true,
        source_location: true,
    };
    let service_config = ServiceConfig {
        environment: "test".to_owned(),
        version: "0.1.0".to_owned(),
        availability_zone: None,
    };

    assert!(
        init_telemetry(&otel_config, &logging_config, &service_config, "fixture")
            .unwrap_err()
            .to_string()
            .contains("parse logging.level")
    );

    logging_config.level = "warn".to_owned();
    logging_config.non_blocking = true;

    assert!(
        init_telemetry(&otel_config, &logging_config, &service_config, "fixture")
            .unwrap_err()
            .to_string()
            .contains("init_telemetry_with_guard")
    );

    init_telemetry_with_guard(&otel_config, &logging_config, &service_config, "fixture")
        .unwrap()
        .shutdown();
}
