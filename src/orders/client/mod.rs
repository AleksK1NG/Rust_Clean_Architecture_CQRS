//! HTTP clients for Catalog and Billing.

mod billing_client;
mod catalog_client;
mod constants;

use self::constants::{HTTP_SCHEME, HTTPS_SCHEME, INVALID_SERVICE_URL};
pub use billing_client::BillingHttpClient;
pub use catalog_client::CatalogHttpClient;

use reqwest::{Client, Url};

/// Validate the base URL and preserve its path when joining relative endpoints.
pub fn service_endpoint(service_address: &str) -> anyhow::Result<Url> {
    let mut service_url = Url::parse(service_address)?;
    // Accept an HTTP(S) base URL with a host and no credentials, query or fragment.
    anyhow::ensure!(
        matches!(service_url.scheme(), HTTP_SCHEME | HTTPS_SCHEME)
            && service_url.host_str().is_some()
            && service_url.username().is_empty()
            && service_url.password().is_none()
            && service_url.query().is_none()
            && service_url.fragment().is_none(),
        INVALID_SERVICE_URL
    );

    if !service_url.path().ends_with('/') {
        service_url.set_path(&format!("{}/", service_url.path()));
    }

    Ok(service_url)
}

/// An HTTP connection pool for a single outbound service.
pub fn service_http_client(request_timeout_ms: u64) -> anyhow::Result<Client> {
    Ok(Client::builder()
        .timeout(std::time::Duration::from_millis(request_timeout_ms))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}
