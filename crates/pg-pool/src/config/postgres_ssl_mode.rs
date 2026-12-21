//! TLS mode to Postgres.

use serde::Deserialize;

/// TLS Mode to Postgres Server Certificate is always checked by `ca_cert_path`, including the host name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PostgresSslMode {
    /// No TLS.
    #[default]
    Disable,
    /// TLS, if the server supports it, otherwise an open connection.
    Prefer,
    /// Only TLS.
    Require,
}
