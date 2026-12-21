//! Connect to one Postgres or pgbouncer and its pool settings.

use std::fmt;
use std::time::Duration;

use anyhow::ensure;
use serde::Deserialize;

use crate::config::PostgresSslMode;

/// Connect to Postgres (or pgbouncer) and pool settings.
#[derive(Clone, Deserialize)]
pub struct PostgresConfig {
    pub host: String,
    pub port: u16,
    pub dbname: String,
    pub user: String,
    /// In Prode comes from Secret through a variable environment.
    pub password: String,
    /// TLS to server; deactivated. `prefer` and `require` require feature `tls` and `ca_cert_path`.
    #[serde(default)]
    pub ssl_mode: PostgresSslMode,
    /// PEM with CA, which signed the server certificate.
    #[serde(default)]
    pub ca_cert_path: Option<String>,
    /// The upper limit of the pool connections at the instant.
    pub max_connections: usize,
    /// How long to wait for a free connection from the pool?
    pub acquire_timeout_ms: u64,
    /// How long to wait for the installation of the connection?
    pub connect_timeout_ms: u64,
    /// `statement_timeout` of every transaction.
    pub statement_timeout_ms: u64,
}

impl PostgresConfig {
    /// Validates shared PostgreSQL connection and pool settings.
    ///
    /// # Errors
    ///
    /// Returns an error containing the path of the invalid setting.
    pub fn validate(&self, config_key: &str) -> anyhow::Result<()> {
        ensure!(self.max_connections > 0, "{config_key}.max_connections must be > 0");

        // Bound both the wait for a pooled connection and the time to open a new one.
        ensure!(
            self.acquire_timeout_ms > 0 && self.connect_timeout_ms > 0,
            "{config_key}.acquire_timeout_ms and {config_key}.connect_timeout_ms must be > 0",
        );

        // A trusted CA is required whenever TLS is enabled.
        ensure!(
            self.ssl_mode == PostgresSslMode::Disable || self.ca_cert_path.is_some(),
            "{config_key}.ca_cert_path is required when {config_key}.ssl_mode is not disable",
        );

        Ok(())
    }

    /// Timeout of getting a connection from the pool.
    pub fn acquire_timeout(&self) -> Duration {
        Duration::from_millis(self.acquire_timeout_ms)
    }

    /// Timeout of connection installation.
    pub fn connect_timeout(&self) -> Duration {
        Duration::from_millis(self.connect_timeout_ms)
    }

    /// Timeout of one SQL request in a transaction.
    pub fn statement_timeout(&self) -> Duration {
        Duration::from_millis(self.statement_timeout_ms)
    }
}

impl fmt::Debug for PostgresConfig {
    /// The password is masked so that the config can be safely logged.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PostgresConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("dbname", &self.dbname)
            .field("user", &self.user)
            .field("password", &"***")
            .field("ssl_mode", &self.ssl_mode)
            .field("ca_cert_path", &self.ca_cert_path)
            .field("max_connections", &self.max_connections)
            .field("acquire_timeout_ms", &self.acquire_timeout_ms)
            .field("connect_timeout_ms", &self.connect_timeout_ms)
            .field("statement_timeout_ms", &self.statement_timeout_ms)
            .finish()
    }
}
