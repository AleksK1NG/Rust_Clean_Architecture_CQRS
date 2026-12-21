//! Prometheus: explicit `Registry`, standard service metrics and coding for `/metrics`.
//!
//! Config - [`MetricsConfig`]: the service includes it in its config and transfers it to [`register_standard_metrics`].

mod config;
mod registry;
mod runtime_collector;

pub use config::MetricsConfig;
pub use prometheus;
pub use registry::{encode_metrics, register_build_info, register_metric, register_process_metrics, register_standard_metrics};
pub use runtime_collector::TokioRuntimeCollector;
