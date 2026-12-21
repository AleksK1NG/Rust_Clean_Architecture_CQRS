//! Metrics registration and coding for `/metrics`.

use anyhow::Context;
use prometheus::{IntGaugeVec, Opts, Registry, TextEncoder, core::Collector};

use crate::config::MetricsConfig;
use crate::runtime_collector::TokioRuntimeCollector;

/// Registers `{metric_prefix}_build_info{version}` and the process metrics and tokio runtime included in the config.
///
/// # Errors
///
/// Metrics with this name are already registered or runtime metrics are included outside of tokio runtime.
pub fn register_standard_metrics(metrics_registry: &Registry, metrics_config: &MetricsConfig, service_version: &str) -> prometheus::Result<()> {
    register_build_info(metrics_registry, &format!("{}_build_info", metrics_config.metric_prefix), service_version)?;

    if metrics_config.process_metrics {
        register_process_metrics(metrics_registry)?;
    }

    if metrics_config.runtime_metrics {
        TokioRuntimeCollector::register(metrics_registry)?;
    }

    Ok(())
}

/// Registers the metric in `metrics_registry` and returns it: `prometheus` metrics are cheap clones of the general state.
/// so the back copy writes in the same way that `/metrics` does.
///
/// # Errors
///
/// A metric with that name has already been registered.
pub fn register_metric<M: Collector + Clone + 'static>(metrics_registry: &Registry, metric_collector: M) -> prometheus::Result<M> {
    metrics_registry.register(Box::new(metric_collector.clone()))?;

    Ok(metric_collector)
}

/// Registers `{metric_name}{version} 1`: build version for dashboards.
///
/// # Errors
///
/// A metric with that name has already been registered.
pub fn register_build_info(metrics_registry: &Registry, metric_name: &str, service_version: &str) -> prometheus::Result<()> {
    let build_info = IntGaugeVec::new(Opts::new(metric_name, "Build information, value is always 1."), &["version"])?;
    build_info.with_label_values(&[service_version]).set(1);

    metrics_registry.register(Box::new(build_info))
}

/// Registers standard `process_*` (CPU, RSS, virtual memory, FD, streams, start time).
/// Read from `/proc`, so only on Linux; on other OSes - no-op.
///
/// # Errors
///
/// A metric with that name has already been registered.
pub fn register_process_metrics(metrics_registry: &Registry) -> prometheus::Result<()> {
    #[cfg(target_os = "linux")]
    metrics_registry.register(Box::new(prometheus::process_collector::ProcessCollector::for_self()))?;
    #[cfg(not(target_os = "linux"))]
    let _ = metrics_registry;

    Ok(())
}

/// Encodes all `metrics_registry` metrics in text exposition format.
///
/// # Errors
///
/// Coding error.
pub fn encode_metrics(metrics_registry: &Registry) -> anyhow::Result<String> {
    TextEncoder::new()
        .encode_to_string(&metrics_registry.gather())
        .context("encode prometheus metrics")
}
