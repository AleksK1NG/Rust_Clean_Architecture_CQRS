use super::Order;
use serde::{Deserialize, Serialize};

/// Commercial snapshot only. Delivery contacts live outside the indexed order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderSearchProjection(pub Order);

impl OrderSearchProjection {
    pub fn order(&self) -> &Order {
        &self.0
    }

    pub fn into_order(self) -> Order {
        self.0
    }
}

impl From<Order> for OrderSearchProjection {
    fn from(order: Order) -> Self {
        Self(order)
    }
}
