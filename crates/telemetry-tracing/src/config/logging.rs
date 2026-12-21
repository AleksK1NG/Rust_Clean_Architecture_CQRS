//! Logs.

use serde::Deserialize;

use crate::config::LogFormat;

/// Logs.
#[derive(Debug, Clone, Deserialize)]
pub struct LoggingConfig {
    /// `EnvFilter` directive, e.g. `info,rdkafka=warn`.
    pub level: String,
    /// Format; default JSON.
    #[serde(default)]
    pub format: LogFormat,
    /// Write in stdout from a separate thread through a buffer: service streams do not wait for stdout, when the buffer is overflowed, lines are lost.
    /// Demands [`crate::observability::init_telemetry_with_guard`].
    #[serde(default)]
    pub non_blocking: bool,
    /// Add the name and id of the thread to the log string.
    #[serde(default)]
    pub thread_fields: bool,
    /// Add the file and the source line number to the log string.
    #[serde(default)]
    pub source_location: bool,
}
