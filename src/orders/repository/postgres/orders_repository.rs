use super::queries::{
    GET_DELIVERY_SQL, GET_ORDER_BY_ID_FOR_UPDATE_SQL, GET_ORDER_BY_ID_SQL, INSERT_DELIVERY_SQL, INSERT_ORDER_SQL, LIST_ORDERS_BY_CUSTOMER_ID_SQL,
    UPDATE_ORDER_STATUS_BY_ID_SQL,
};
use crate::orders::domain::{DeliveryDetails, Order, OrderError, OrderId};
use crate::orders::ports::OrdersRepository;
use crate::orders::usecase::ListCustomerOrdersQuery;
use crate::orders::usecase::OrdersError;
use async_trait::async_trait;
use pg_pool::{DbExecutorExt, DbPool};
use std::sync::Arc;

pub struct OrdersPgRepository {
    db_pool: Arc<DbPool>,
}

impl OrdersPgRepository {
    pub fn new(db_pool: Arc<DbPool>) -> Self {
        Self { db_pool }
    }
}

/// Load one order using the selected locking policy.
async fn query_order_by_id(executor: impl DbExecutorExt, find_order_sql: &str, order_id: OrderId) -> Result<Option<Order>, OrdersError> {
    let order_row = executor.query_opt(find_order_sql, &[&order_id.as_uuid()]).await?;

    order_row.as_ref().map(Order::try_from).transpose().map_err(|error| {
        // Separate malformed JSON and invalid order snapshots from database failures.
        if error.is::<serde_json::Error>() || error.is::<OrderError>() {
            return OrdersError::InvalidStoredOrder(error);
        }

        OrdersError::internal(error)
    })
}

#[async_trait]
impl OrdersRepository for OrdersPgRepository {
    async fn insert_order(&self, order: &Order, delivery: &DeliveryDetails) -> Result<(), OrdersError> {
        let executor = self.db_pool.transaction_executor()?;

        executor
            .execute(
                INSERT_ORDER_SQL,
                &[
                    &order.id().as_uuid(),
                    &order.customer_id().as_uuid(),
                    &order.status().as_str(),
                    &order.version().revision(),
                    &serde_json::to_value(order.items()).map_err(OrdersError::internal)?,
                    &order.total().cents(),
                    &order.currency().as_str(),
                    &order.created_at(),
                    &serde_json::to_value(&order.snapshot().checkout).map_err(OrdersError::internal)?,
                    &serde_json::to_value(&order.snapshot().milestones).map_err(OrdersError::internal)?,
                ],
            )
            .await?;

        let details = serde_json::to_value(delivery).map_err(OrdersError::internal)?;

        executor.execute(INSERT_DELIVERY_SQL, &[&order.id().as_uuid(), &details]).await?;

        Ok(())
    }

    async fn delivery_by_order_id(&self, order_id: OrderId) -> Result<DeliveryDetails, OrdersError> {
        let executor = self.db_pool.executor();

        let row = executor.query_one(GET_DELIVERY_SQL, &[&order_id.as_uuid()]).await?;

        serde_json::from_value(row.try_get("details")?).map_err(OrdersError::internal)
    }

    async fn get_order_by_id(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError> {
        query_order_by_id(self.db_pool.executor(), GET_ORDER_BY_ID_SQL, order_id).await
    }

    async fn get_order_by_id_for_update(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError> {
        query_order_by_id(self.db_pool.transaction_executor()?, GET_ORDER_BY_ID_FOR_UPDATE_SQL, order_id).await
    }

    async fn list_orders_by_customer_id(&self, customer_orders_filter: &ListCustomerOrdersQuery, order_limit: u32) -> Result<Vec<Order>, OrdersError> {
        let executor = self.db_pool.executor();

        let order_rows = executor
            .query(
                LIST_ORDERS_BY_CUSTOMER_ID_SQL,
                &[
                    &customer_orders_filter.customer_id.as_uuid(),
                    &customer_orders_filter.before.map(OrderId::as_uuid),
                    &customer_orders_filter.active_only,
                    &i64::from(order_limit),
                ],
            )
            .await?;

        order_rows.iter().map(|order_row| Order::try_from(order_row).map_err(OrdersError::internal)).collect()
    }

    async fn update_order_status_by_id(&self, order: &Order) -> Result<(), OrdersError> {
        let executor = self.db_pool.transaction_executor()?;

        executor
            .execute(
                UPDATE_ORDER_STATUS_BY_ID_SQL,
                &[
                    &order.id().as_uuid(),
                    &order.status().as_str(),
                    &order.version().revision(),
                    &order.updated_at(),
                    &serde_json::to_value(&order.snapshot().milestones).map_err(OrdersError::internal)?,
                ],
            )
            .await?;

        Ok(())
    }
}
