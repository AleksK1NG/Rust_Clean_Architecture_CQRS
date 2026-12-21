//! List orders for a customer.

use super::constants::INVALID_CUSTOMER_OR_PAGE_LIMIT;
use crate::orders::domain::{CustomerId, Order, OrderId};
use crate::orders::ports::OrdersRepository;
use crate::orders::usecase::OrdersError;
use std::num::NonZeroU32;
use std::sync::Arc;

/// Filters and cursor for listing a customer's orders.
#[derive(Debug)]
pub struct ListCustomerOrdersQuery {
    /// ID of the customer whose orders to list.
    pub customer_id: CustomerId,
    /// Exclude cancelled and completed orders when true. Defaults to false.
    pub active_only: bool,
    /// Last order ID from the previous page. Omit for the first page.
    pub before: Option<OrderId>,
    /// Maximum orders to return. Omit to use the service's configured page limit.
    pub limit: Option<u32>,
}

impl ListCustomerOrdersQuery {
    /// Use the configured maximum when the customer omits the page size.
    fn validated_limit(&self, max_limit: u32) -> Result<u32, OrdersError> {
        let order_limit = self.limit.unwrap_or(max_limit);

        // Require a non-nil customer ID and a page size within the configured range.
        if self.customer_id.as_uuid().is_nil() || order_limit == 0 || order_limit > max_limit {
            return Err(OrdersError::Invalid(INVALID_CUSTOMER_OR_PAGE_LIMIT));
        }

        Ok(order_limit)
    }
}

/// Reads customer order history from PostgreSQL.
pub struct ListCustomerOrdersQueryHandler {
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) max_list_limit: NonZeroU32,
}

impl ListCustomerOrdersQueryHandler {
    /// Validates the page size and returns matching orders newest first.
    #[tracing::instrument(name = "OrdersUseCase.list_orders_by_customer", skip_all, fields(customer_id = %list_customer_orders_query.customer_id))]
    pub async fn handle(&self, list_customer_orders_query: ListCustomerOrdersQuery) -> Result<Vec<Order>, OrdersError> {
        let order_limit = list_customer_orders_query.validated_limit(self.max_list_limit.get())?;

        self.orders_repository.list_orders_by_customer_id(&list_customer_orders_query, order_limit).await
    }
}
