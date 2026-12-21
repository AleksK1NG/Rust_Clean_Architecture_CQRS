//! Connection settings shared by the standalone examples.
use pg_pool::PostgresConfig;
use std::env;

/// Use a dedicated tutorial database. Never print the password.
pub fn config() -> anyhow::Result<PostgresConfig> {
    Ok(PostgresConfig {
        host: env::var("PGHOST").unwrap_or_else(|_| "localhost".into()),
        port: env::var("PGPORT").unwrap_or_else(|_| "5432".into()).parse()?,
        dbname: env::var("PGDATABASE")?,
        user: env::var("PGUSER")?,
        password: env::var("PGPASSWORD")?,
        ssl_mode: Default::default(),
        ca_cert_path: None,
        max_connections: 4,
        acquire_timeout_ms: 2000,
        connect_timeout_ms: 3000,
        statement_timeout_ms: 5000,
    })
}
