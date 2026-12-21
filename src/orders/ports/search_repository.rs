use crate::orders::domain::OrderSearchProjection;
use crate::orders::usecase::{OrdersError, SearchOrdersQuery, SearchResults};
use async_trait::async_trait;

/// Applies order snapshots to the search index. Older revisions cannot replace newer ones.
#[async_trait]
pub trait OrderProjectionRepository: Send + Sync {
    async fn index_order(&self, order_search_projection: &OrderSearchProjection) -> Result<(), OrdersError>;
}

/// Queries the asynchronously updated search index.
#[async_trait]
pub trait OrderSearchRepository: Send + Sync {
    async fn search_orders(&self, search_filter: &SearchOrdersQuery, search_limit: u32) -> Result<SearchResults, OrdersError>;
}
