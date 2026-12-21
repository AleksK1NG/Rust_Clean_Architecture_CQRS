//! Service observability from the `telemetry-*` crates. Logs and traces are always available.
//!
//! Features: `metrics` - Prometheus, `axum` - layers of the HTTP server and samples, `tonic` - interceptors of the gRPC server.
//! Config - [`TelemetryConfig`]; parts of the config can be used separately.

mod config;

pub use config::TelemetryConfig;
#[cfg(feature = "metrics")]
pub use telemetry_metrics as metrics;
#[cfg(feature = "metrics")]
pub use telemetry_metrics::MetricsConfig;
pub use telemetry_tracing::{LogFormat, LoggingConfig, OtelConfig, SdkTracerProvider, ServiceConfig, observability};

#[cfg(all(feature = "axum", feature = "metrics"))]
pub use telemetry_axum::http_metrics;
#[cfg(feature = "axum")]
pub use telemetry_axum::{http_layers, probes, request_headers};

#[cfg(feature = "tonic")]
pub use telemetry_tonic::grpc_interceptors;
#[cfg(all(feature = "tonic", feature = "metrics"))]
pub use telemetry_tonic::grpc_metrics;
