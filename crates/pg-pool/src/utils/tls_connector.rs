//! TLS to Postgres: Config check and connection manager on rustls (feature `tls`).

use anyhow::Context;
use deadpool_postgres::{Manager, ManagerConfig, tokio_postgres};

use crate::config::PostgresConfig;

/// The path to CA for TLS modes. Without feature `tls` or without CA is an error, not a connection without encryption.
///
/// # Errors
///
/// Crate is assembled without feature `tls` or `ca_cert_path`.
pub(crate) fn require_ca_cert_path(postgres_config: &PostgresConfig) -> anyhow::Result<&str> {
    anyhow::ensure!(
        cfg!(feature = "tls"),
        "ssl_mode {:?} requires the `tls` feature of pg-pool",
        postgres_config.ssl_mode
    );

    postgres_config
        .ca_cert_path
        .as_deref()
        .with_context(|| format!("ssl_mode {:?} requires ca_cert_path", postgres_config.ssl_mode))
}

/// TLS connection manager and CA server certificate verification from the config.
///
/// # Errors
///
/// Not given `ca_cert_path`, CA does not read or parse as PEM.
#[cfg(feature = "tls")]
pub(crate) fn build_tls_manager(
    postgres_config: &PostgresConfig,
    postgres_client_config: tokio_postgres::Config,
    manager_config: ManagerConfig,
) -> anyhow::Result<Manager> {
    let tls_connector = build_tls_connector(require_ca_cert_path(postgres_config)?)?;

    Ok(Manager::from_config(postgres_client_config, tls_connector, manager_config))
}

/// Without feature `tls`, encrypted modes are unavailable: an error instead of a connection without encryption.
///
/// # Errors
///
/// Always: Crate collected without feature `tls`.
#[cfg(not(feature = "tls"))]
pub(crate) fn build_tls_manager(
    postgres_config: &PostgresConfig,
    _postgres_client_config: tokio_postgres::Config,
    _manager_config: ManagerConfig,
) -> anyhow::Result<Manager> {
    require_ca_cert_path(postgres_config)?;

    anyhow::bail!("pg-pool is built without the `tls` feature")
}

/// TLS connector with CA from the file. The provider is clearly stated: `ClientConfig::builder()` panics if two rustls providers are included in the application.
#[cfg(feature = "tls")]
fn build_tls_connector(ca_cert_path: &str) -> anyhow::Result<tokio_postgres_rustls::MakeRustlsConnect> {
    use std::sync::Arc;

    use rustls::pki_types::{CertificateDer, pem::PemObject};
    use rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs};

    let mut root_cert_store = RootCertStore::empty();

    for ca_certificate in CertificateDer::pem_file_iter(ca_cert_path).with_context(|| format!("read postgres CA from {ca_cert_path}"))? {
        let ca_certificate = ca_certificate.with_context(|| format!("parse postgres CA from {ca_cert_path}"))?;

        root_cert_store
            .add(ca_certificate)
            .with_context(|| format!("invalid postgres CA in {ca_cert_path}"))?;
    }

    anyhow::ensure!(!root_cert_store.is_empty(), "no certificates in postgres CA file {ca_cert_path}");

    let tls_config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .context("configure TLS protocol versions")?
        .with_root_certificates(root_cert_store)
        .with_no_client_auth();

    Ok(tokio_postgres_rustls::MakeRustlsConnect::new(tls_config))
}
