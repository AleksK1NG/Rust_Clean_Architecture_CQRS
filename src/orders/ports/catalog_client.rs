pub use crate::orders::domain::CatalogProduct;
use crate::orders::domain::ProductId;
use crate::orders::usecase::OrdersError;
use async_trait::async_trait;

/// Looks up current prices and availability for a batch of products.
#[async_trait]
pub trait CatalogClient: Send + Sync {
    async fn lookup_products(&self, product_ids: &[ProductId]) -> Result<Vec<CatalogProduct>, OrdersError>;
}
