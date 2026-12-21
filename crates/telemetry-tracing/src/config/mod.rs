//! Config sections of telemetry: logs, tracks, the identity of the instance.

mod log_format;
mod logging;
mod otel;
mod service;

pub use log_format::LogFormat;
pub use logging::LoggingConfig;
pub use otel::OtelConfig;
pub use service::ServiceConfig;
