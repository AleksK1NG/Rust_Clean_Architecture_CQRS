//! Log format.

use serde::Deserialize;

/// Log format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    /// Structured JSON, by writing to a line.
    #[default]
    Json,
    /// One-line human-readable logs.
    Text,
}
