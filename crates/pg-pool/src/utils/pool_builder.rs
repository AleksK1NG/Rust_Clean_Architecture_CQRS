//! Assembling connection parameters and deadpool pool.

use anyhow::Context;
use deadpool_postgres::{
    Manager, ManagerConfig, Pool, RecyclingMethod, Runtime,
    tokio_postgres::{self, config::SslMode},
};

use crate::config::{PostgresConfig, PostgresSslMode};
use crate::utils::tls_connector::build_tls_manager;

/// Connection options from the config; common to the pool and a separate `LISTEN` connection. `application_name` is visible in `pg_stat_activity`.
pub fn build_pg_config(postgres_config: &PostgresConfig, application_name: &str) -> tokio_postgres::Config {
    let mut postgres_client_config = tokio_postgres::Config::new();
    postgres_client_config
        .host(&postgres_config.host)
        .port(postgres_config.port)
        .dbname(&postgres_config.dbname)
        .user(&postgres_config.user)
        .password(&postgres_config.password)
        .application_name(application_name)
        .connect_timeout(postgres_config.connect_timeout())
        .ssl_mode(match postgres_config.ssl_mode {
            PostgresSslMode::Disable => SslMode::Disable,
            PostgresSslMode::Prefer => SslMode::Prefer,
            PostgresSslMode::Require => SslMode::Require,
        });

    postgres_client_config
}

/// Builds a deadpool pool for a single server; connections open lazily.
///
/// Recycling `Fast` (without `DISCARD ALL`) is compatible with pgbouncer transaction mode and does not reset the prepared statement cache.
///
/// # Errors
///
/// Wrong Pool Configuration or TLS.
pub(crate) fn build_pool(postgres_config: &PostgresConfig, application_name: &str) -> anyhow::Result<Pool> {
    Pool::builder(build_manager(postgres_config, application_name)?)
        .max_size(postgres_config.max_connections)
        .wait_timeout(Some(postgres_config.acquire_timeout()))
        .create_timeout(Some(postgres_config.connect_timeout()))
        .runtime(Runtime::Tokio1)
        .build()
        .with_context(|| format!("build postgres pool for {}:{}", postgres_config.host, postgres_config.port))
}

/// Connection Manager: No TLS with `ssl_mode: disable`, otherwise with server certificate verification.
fn build_manager(postgres_config: &PostgresConfig, application_name: &str) -> anyhow::Result<Manager> {
    let postgres_client_config = build_pg_config(postgres_config, application_name);
    let manager_config = ManagerConfig {
        recycling_method: RecyclingMethod::Fast,
    };

    if postgres_config.ssl_mode == PostgresSslMode::Disable {
        return Ok(Manager::from_config(postgres_client_config, tokio_postgres::NoTls, manager_config));
    }

    build_tls_manager(postgres_config, postgres_client_config, manager_config)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use deadpool_postgres::tokio_postgres::config::{Host, SslMode};

    use super::build_pg_config;
    use crate::{PostgresConfig, PostgresSslMode};

    #[test]
    fn forwards_connection_settings_and_ssl_mode() {
        let mut postgres_config = PostgresConfig {
            host: "database.example".to_owned(),
            port: 15432,
            dbname: "fixtures".to_owned(),
            user: "tester".to_owned(),
            password: "fixture-password".to_owned(),
            ssl_mode: PostgresSslMode::Disable,
            ca_cert_path: None,
            max_connections: 5,
            acquire_timeout_ms: 100,
            connect_timeout_ms: 250,
            statement_timeout_ms: 0,
        };

        for (configured_mode, expected_mode) in [
            (PostgresSslMode::Disable, SslMode::Disable),
            (PostgresSslMode::Prefer, SslMode::Prefer),
            (PostgresSslMode::Require, SslMode::Require),
        ] {
            postgres_config.ssl_mode = configured_mode;
            let driver_config = build_pg_config(&postgres_config, "pool-test");

            assert_eq!(driver_config.get_hosts(), &[Host::Tcp(postgres_config.host.clone())]);
            assert_eq!(driver_config.get_ports(), &[15432]);
            assert_eq!(driver_config.get_dbname(), Some("fixtures"));
            assert_eq!(driver_config.get_user(), Some("tester"));
            assert_eq!(driver_config.get_application_name(), Some("pool-test"));
            assert_eq!(driver_config.get_connect_timeout(), Some(&Duration::from_millis(250)));
            assert_eq!(driver_config.get_ssl_mode(), expected_mode);
            assert!(!format!("{postgres_config:?}").contains(&postgres_config.password));
        }
    }
}
