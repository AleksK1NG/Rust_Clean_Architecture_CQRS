//! General telemetry configuration.

use serde::Deserialize;
#[cfg(feature = "metrics")]
use telemetry_metrics::MetricsConfig;
use telemetry_tracing::{LoggingConfig, OtelConfig, SdkTracerProvider, ServiceConfig, observability};

/// Configuration of telemetry in its entirety: the service includes it in its config.
#[derive(Debug, Clone, Deserialize)]
pub struct TelemetryConfig {
    pub service: ServiceConfig,
    pub logging: LoggingConfig,
    pub otel: OtelConfig,
    #[cfg(feature = "metrics")]
    pub metrics: MetricsConfig,
}

impl TelemetryConfig {
    /// Provider must be closed via `observability::shutdown_telemetry`.
    ///
    /// # Errors
    ///
    /// A faulty log filter, an error in creating an OTLP exporter, subscriber has already been installed.
    pub fn init_tracing(&self, service_name: &'static str) -> anyhow::Result<Option<SdkTracerProvider>> {
        observability::init_telemetry(&self.otel, &self.logging, &self.service, service_name)
    }
}
