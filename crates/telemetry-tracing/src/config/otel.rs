//! OpenTelemetry Traces.

use serde::Deserialize;

/// OpenTelemetry Tracks (OTLP gRPC)
#[derive(Debug, Clone, Deserialize)]
pub struct OtelConfig {
    pub enabled: bool,
    pub endpoint: String,
    /// Share of sampled tracks, `0.0..=1.0`.
    pub sample_ratio: f64,
}
