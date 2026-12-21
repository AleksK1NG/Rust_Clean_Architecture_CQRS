use super::constants::{INVALID_SEARCH_FILTER, MISSING_SEARCH_TOTAL};
use crate::orders::domain::{CustomerId, FulfillmentMethod, Money, OrderId, OrderSearchProjection, OrderStatus, ProductId, Quantity, SalesChannel, Sku};
use crate::orders::ports::OrderSearchRepository;
use crate::orders::usecase::OrdersError;
use chrono::{DateTime, Utc};
use std::hash::{DefaultHasher, Hasher};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Default, serde::Serialize)]
pub struct SearchOrdersQuery {
    pub query: Option<String>,
    pub order_id: Option<OrderId>,
    pub order_number: Option<String>,
    pub customer_id: Option<CustomerId>,
    pub product_id: Option<ProductId>,
    pub sku: Option<Sku>,
    pub title: Option<String>,
    pub brand: Option<String>,
    pub category: Option<String>,
    pub status: Option<OrderStatus>,
    pub currency: Option<String>,
    pub sales_channel: Option<SalesChannel>,
    pub fulfillment_method: Option<FulfillmentMethod>,
    pub min_total: Option<Money>,
    pub max_total: Option<Money>,
    pub min_unit_price: Option<Money>,
    pub max_unit_price: Option<Money>,
    pub min_quantity: Option<Quantity>,
    pub max_quantity: Option<Quantity>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub updated_from: Option<DateTime<Utc>>,
    pub updated_to: Option<DateTime<Utc>>,
    pub sort_by: Option<String>,
    pub sort_order: Option<String>,
    pub limit: Option<u32>,

    #[serde(skip)]
    pub cursor: Option<String>,
    #[serde(skip)]
    pub page: Option<u32>,
}

pub struct SearchResults {
    pub orders: Vec<OrderSearchProjection>,
    pub total: Option<u64>,
}

/// Searches the asynchronous projection of orders.
pub struct SearchOrdersQueryHandler {
    repository: Arc<dyn OrderSearchRepository>,
    max_limit: u32,
}

impl SearchOrdersQueryHandler {
    /// Limits the maximum page size for search requests.
    pub fn new(search_repository: Arc<dyn OrderSearchRepository>, max_limit: u32) -> Self {
        Self {
            repository: search_repository,
            max_limit,
        }
    }

    pub async fn cursor(&self, mut filters: SearchOrdersQuery) -> Result<(Vec<OrderSearchProjection>, Option<String>), OrdersError> {
        let limit = filters.validate_and_normalize(self.max_limit)?;

        let mut matches = self.repository.search_orders(&filters, limit + 1).await?.orders;

        let next_cursor = if matches.len() > limit as usize {
            matches.truncate(limit as usize);

            matches.last().map(|last_projection| filters.encode(last_projection.order())).transpose()?
        } else {
            None
        };

        Ok((matches, next_cursor))
    }

    pub async fn page(&self, mut filters: SearchOrdersQuery) -> Result<(Vec<OrderSearchProjection>, u32, u64), OrdersError> {
        let page = filters.page.unwrap_or(1);
        filters.page = Some(page);

        let limit = filters.validate_and_normalize(self.max_limit)?;

        let matches = self.repository.search_orders(&filters, limit).await?;

        let total = matches.total.ok_or_else(|| OrdersError::internal(anyhow::anyhow!(MISSING_SEARCH_TOTAL)))?;

        Ok((matches.orders, page, total))
    }
}

impl SearchOrdersQuery {
    fn validate_and_normalize(&mut self, max_limit: u32) -> Result<u32, OrdersError> {
        self.query = self.query.as_deref().map(|text| text.trim().to_owned());

        let limit = self.limit.unwrap_or(max_limit);
        if limit == 0
            || limit >= 10_000
            || limit > max_limit
            || self.page.is_some_and(|page| page == 0 || u64::from(page) * u64::from(limit) > 10_000)
            || !matches!(self.sort_by.as_deref(), None | Some("created_at" | "updated_at"))
            || !matches!(self.sort_order.as_deref(), None | Some("asc" | "desc"))
        {
            return Err(OrdersError::Invalid(INVALID_SEARCH_FILTER));
        }

        let texts = [&self.query, &self.order_number, &self.title, &self.brand, &self.category, &self.currency];
        if texts.into_iter().flatten().any(|text| text.trim().is_empty() || text.len() > 256)
            || self.sku.as_ref().is_some_and(|sku| sku.as_str().len() > 256)
            || self.order_id.is_some_and(|id| id.as_uuid().is_nil())
            || self.customer_id.is_some_and(|id| id.as_uuid().is_nil())
            || self.product_id.is_some_and(|id| id.as_uuid().is_nil())
        {
            return Err(OrdersError::Invalid(INVALID_SEARCH_FILTER));
        }

        for (lower, upper) in [(self.min_total, self.max_total), (self.min_unit_price, self.max_unit_price)] {
            if lower.zip(upper).is_some_and(|(minimum, maximum)| minimum > maximum) {
                return Err(OrdersError::Invalid(INVALID_SEARCH_FILTER));
            }
        }

        if self.min_quantity.zip(self.max_quantity).is_some_and(|(minimum, maximum)| minimum > maximum)
            || self.from.zip(self.to).is_some_and(|(start, end)| start > end)
            || self.updated_from.zip(self.updated_to).is_some_and(|(start, end)| start > end)
        {
            return Err(OrdersError::Invalid(INVALID_SEARCH_FILTER));
        }

        Ok(limit)
    }

    // Detect accidental reuse with different filters. This is not an authorization token.
    fn fingerprint(&self) -> Result<u64, OrdersError> {
        let encoded = serde_json::to_vec(self).map_err(OrdersError::internal)?;

        let mut hasher = DefaultHasher::new();
        hasher.write(&encoded);

        Ok(hasher.finish())
    }

    fn encode(&self, order: &crate::orders::domain::Order) -> Result<String, OrdersError> {
        let timestamp = if self.sort_by.as_deref() == Some("updated_at") {
            order.updated_at()
        } else {
            order.created_at()
        };

        Ok(format!(
            "{:016x}{}{:016x}",
            timestamp.timestamp_millis(),
            order.id().as_uuid().simple(),
            self.fingerprint()?
        ))
    }

    pub(crate) fn after(&self) -> Result<Option<(i64, OrderId)>, OrdersError> {
        let Some(cursor) = &self.cursor else { return Ok(None) };

        if cursor.len() != 64 || !cursor.is_ascii() || cursor[48..] != format!("{:016x}", self.fingerprint()?) {
            return Err(OrdersError::Invalid(INVALID_SEARCH_FILTER));
        }

        let millis = i64::from_str_radix(&cursor[..16], 16).map_err(|_| OrdersError::Invalid(INVALID_SEARCH_FILTER))?;
        let id = Uuid::parse_str(&cursor[16..48]).map_err(|_| OrdersError::Invalid(INVALID_SEARCH_FILTER))?;

        Ok(Some((millis, id.into())))
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/orders/search_orders.rs"]
mod tests;
