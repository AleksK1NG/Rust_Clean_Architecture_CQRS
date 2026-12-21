use crate::orders::domain::{DeliveryDetails, Order, OrderId};
use crate::orders::usecase::{ListCustomerOrdersQuery, OrdersError};
use async_trait::async_trait;

/// Reads and persists orders in the current application context.
#[async_trait]
pub trait OrdersRepository: Send + Sync {
    /// Persist the initial snapshot in the caller’s transaction.
    async fn insert_order(&self, order: &Order, delivery: &DeliveryDetails) -> Result<(), OrdersError>;

    async fn delivery_by_order_id(&self, order_id: OrderId) -> Result<DeliveryDetails, OrdersError>;

    /// Read one order without taking a row lock.
    async fn get_order_by_id(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError>;

    /// Locks the order row until the transaction ends.
    async fn get_order_by_id_for_update(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError>;

    /// Read a page of matching orders before the optional cursor, newest first.
    async fn list_orders_by_customer_id(&self, customer_orders_filter: &ListCustomerOrdersQuery, order_limit: u32) -> Result<Vec<Order>, OrdersError>;

    /// Store the new order status, revision and update time.
    async fn update_order_status_by_id(&self, order: &Order) -> Result<(), OrdersError>;
}
