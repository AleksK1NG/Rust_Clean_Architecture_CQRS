//! Migration schemes: the service embeds them through `sqlx::migrate!` and transmits the finished [`Migrator`].

use anyhow::Context;
use sqlx::{Connection, PgConnection, migrate::Migrator};

use crate::config::PostgresConfig;
use crate::utils::migration_connect_options::build_migration_connect_options;

/// Applies missing migrations on a separate connection.
///
/// `Migrator` takes a session-level advisory lock, so running multiple pods at the same time is safe, when connecting directly or through PgBouncer in session mode.
///
/// # Errors
///
/// No connection, SQL migration error, discrepancy in the history of migrations already applied.
#[tracing::instrument(name = "Postgres.run_migrations", skip_all)]
pub async fn run_migrations(postgres_config: &PostgresConfig, migrator: &Migrator, application_name: &str) -> anyhow::Result<()> {
    let connect_options = build_migration_connect_options(postgres_config, application_name)?;
    let server_address = format!("{}:{}/{}", postgres_config.host, postgres_config.port, postgres_config.dbname);

    let mut connection = tokio::time::timeout(postgres_config.connect_timeout(), PgConnection::connect_with(&connect_options))
        .await
        .with_context(|| format!("connect to {server_address}: timed out"))?
        .with_context(|| format!("connect to {server_address}"))?;

    migrator.run(&mut connection).await.context("apply migrations")?;

    connection.close().await.context("close postgres connection")?;

    tracing::info!(migrations_total = migrator.iter().count(), "postgres schema is up to date");

    Ok(())
}
