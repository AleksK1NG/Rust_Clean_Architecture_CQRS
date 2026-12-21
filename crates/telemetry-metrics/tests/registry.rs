use prometheus::{IntCounter, Registry};
use telemetry_metrics::{MetricsConfig, TokioRuntimeCollector, encode_metrics, register_metric, register_standard_metrics};

#[test]
fn exports_registered_values_and_rejects_duplicate_metrics() {
    let metrics_settings = MetricsConfig {
        metric_prefix: "example".to_owned(),
        process_metrics: false,
        runtime_metrics: false,
    };
    let metrics_registry = Registry::new();
    register_standard_metrics(&metrics_registry, &metrics_settings, "1.2.3").unwrap();
    assert!(register_standard_metrics(&metrics_registry, &metrics_settings, "1.2.3").is_err());

    let processed_records_counter = register_metric(&metrics_registry, IntCounter::new("example_records_total", "Processed records").unwrap()).unwrap();
    processed_records_counter.inc_by(3);

    let metrics_output = encode_metrics(&metrics_registry).unwrap();

    assert!(metrics_output.contains("example_build_info{version=\"1.2.3\"} 1"));
    assert!(metrics_output.contains("example_records_total 3"));
    assert!(!metrics_output.contains("tokio_"));
    assert!(!metrics_output.contains("process_"));
}

#[test]
fn tokio_metrics_require_a_runtime_and_report_its_workers() {
    let metrics_registry = Registry::new();
    assert!(TokioRuntimeCollector::register(&metrics_registry).is_err());

    let tokio_runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _runtime_guard = tokio_runtime.enter();
    TokioRuntimeCollector::register(&metrics_registry).unwrap();

    let metrics_output = encode_metrics(&metrics_registry).unwrap();

    assert!(metrics_output.lines().any(|line| line.starts_with("tokio_") && line.ends_with(" 1")));
}
