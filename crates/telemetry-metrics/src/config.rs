//! Configuration of standard service metrics.

use serde::Deserialize;

/// Standard service metrics.
#[derive(Debug, Clone, Deserialize)]
pub struct MetricsConfig {
    /// Prefix service metric: `{metric_prefix}_build_info`.
    pub metric_prefix: String,
    /// Metrics of the `process_*` process; only on Linux, on other OSes, the setting does not change anything.
    #[serde(default = "default_enabled")]
    pub process_metrics: bool,
    /// Tokio runtime `tokio_*` metrics.
    #[serde(default = "default_enabled")]
    pub runtime_metrics: bool,
}

/// Standard metrics are turned on until they are explicitly turned off.
fn default_enabled() -> bool {
    true
}
