//! Logs and tracks of service. Configs — [`LoggingConfig`], [`OtelConfig`], [`ServiceConfig`]: the service includes them in its config.

mod config;
pub mod observability;
mod utils;

pub use config::{LogFormat, LoggingConfig, OtelConfig, ServiceConfig};
pub use opentelemetry_sdk::trace::SdkTracerProvider;
