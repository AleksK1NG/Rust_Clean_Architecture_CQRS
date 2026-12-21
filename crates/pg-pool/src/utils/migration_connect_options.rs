//! Direct sqlx connection settings for migrations.

use sqlx::postgres::{PgConnectOptions, PgSslMode};

use crate::config::{PostgresConfig, PostgresSslMode};
use crate::utils::tls_connector::require_ca_cert_path;

/// `require` corresponds to `VerifyFull`: as in pools, the chain and host name are checked.
///
/// # Errors
///
/// Mode with TLS without feature `tls` or without `ca_cert_path`
pub(crate) fn build_migration_connect_options(postgres_config: &PostgresConfig, application_name: &str) -> anyhow::Result<PgConnectOptions> {
    let connect_options = PgConnectOptions::new()
        .host(&postgres_config.host)
        .port(postgres_config.port)
        .database(&postgres_config.dbname)
        .username(&postgres_config.user)
        .password(&postgres_config.password)
        .application_name(application_name);

    let ssl_mode = match postgres_config.ssl_mode {
        PostgresSslMode::Disable => return Ok(connect_options.ssl_mode(PgSslMode::Disable)),
        PostgresSslMode::Prefer => PgSslMode::Prefer,
        PostgresSslMode::Require => PgSslMode::VerifyFull,
    };

    Ok(connect_options.ssl_mode(ssl_mode).ssl_root_cert(require_ca_cert_path(postgres_config)?))
}
