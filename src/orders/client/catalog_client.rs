//! Batch product lookup over HTTP.

use super::constants::{CATALOG_LOOKUP_PATH, CATALOG_SERVICE};
use crate::orders::domain::OrderError;
use crate::orders::domain::ProductId;
use async_trait::async_trait;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};

use crate::orders::ports::CatalogClient;
use crate::orders::ports::CatalogProduct;
use crate::orders::usecase::OrdersError;

/// Catalog client with its own connection pool.
pub struct CatalogHttpClient {
    http_client: Client,
    lookup_url: Url,
}

impl CatalogHttpClient {
    /// Builds the lookup URL once at startup.
    pub fn new(http_client: Client, endpoint: &Url) -> anyhow::Result<Self> {
        Ok(Self {
            http_client,
            lookup_url: endpoint.join(CATALOG_LOOKUP_PATH)?,
        })
    }
}

#[derive(Serialize)]
struct ProductsLookup<'a> {
    product_ids: &'a [ProductId],
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogOfferDto {
    id: ProductId,
    sku: String,
    title: String,
    description: String,
    brand: String,
    model: String,
    category: String,
    image_urls: Vec<String>,
    attributes: std::collections::BTreeMap<String, String>,
    list_price: i64,
    unit_price: i64,
    currency: String,
    available: bool,
}

impl TryFrom<CatalogOfferDto> for CatalogProduct {
    type Error = OrderError;

    fn try_from(offer: CatalogOfferDto) -> Result<Self, Self::Error> {
        Ok(Self {
            id: offer.id,
            sku: offer.sku.try_into()?,
            title: offer.title,
            description: offer.description,
            brand: offer.brand,
            model: offer.model,
            category: offer.category,
            image_urls: offer.image_urls,
            attributes: offer.attributes,
            list_price: offer.list_price.try_into()?,
            unit_price: offer.unit_price.try_into()?,
            currency: offer.currency.try_into()?,
            available: offer.available,
        })
    }
}

#[async_trait]
impl CatalogClient for CatalogHttpClient {
    #[tracing::instrument(name = "CatalogClient.lookup_products", skip_all, fields(product_count = product_ids.len()))]
    async fn lookup_products(&self, product_ids: &[ProductId]) -> Result<Vec<CatalogProduct>, OrdersError> {
        let catalog_http_response = self
            .http_client
            .post(self.lookup_url.clone())
            .json(&ProductsLookup { product_ids })
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| OrdersError::dependency(CATALOG_SERVICE, error))?;

        let offers: Vec<CatalogOfferDto> = catalog_http_response.json().await.map_err(|error| OrdersError::dependency(CATALOG_SERVICE, error))?;

        validate_catalog_products(&offers)?;

        offers
            .into_iter()
            .filter(|offer| product_ids.contains(&offer.id))
            .map(|offer| CatalogProduct::try_from(offer).map_err(|_| OrdersError::Domain(OrderError::ProductUnavailable)))
            .collect()
    }
}

/// Reject ambiguous offers before matching catalog prices to order lines.
fn validate_catalog_products(products: &[CatalogOfferDto]) -> Result<(), OrdersError> {
    let mut product_ids = std::collections::HashSet::with_capacity(products.len());

    for product in products {
        if !product_ids.insert(product.id) {
            return Err(OrdersError::dependency(CATALOG_SERVICE, anyhow::anyhow!("duplicate product {}", product.id)));
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/orders/catalog_client.rs"]
mod tests;
