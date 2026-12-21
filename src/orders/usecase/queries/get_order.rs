//! Look up an order by ID.

use crate::orders::domain::{DeliveryDetails, Order, OrderId};
use crate::orders::ports::OrdersRepository;
use crate::orders::usecase::OrdersError;
use std::sync::Arc;

/// Read the current state of an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GetOrderQuery {
    pub order_id: OrderId,
}

/// Reads individual orders from PostgreSQL.
pub struct GetOrderQueryHandler {
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
}

impl GetOrderQueryHandler {
    /// Returns the committed order or NotFound if the order does not exist.
    #[tracing::instrument(name = "OrdersUseCase.get_order_by_id", skip_all, fields(order_id = %get_order_query.order_id))]
    pub async fn handle(&self, get_order_query: GetOrderQuery) -> Result<(Order, DeliveryDetails), OrdersError> {
        let order = self.orders_repository.get_order_by_id(get_order_query.order_id).await?.ok_or(OrdersError::NotFound)?;

        let delivery = self.orders_repository.delivery_by_order_id(get_order_query.order_id).await?;

        Ok((order, delivery))
    }
}
