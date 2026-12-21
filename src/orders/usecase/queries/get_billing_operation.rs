//! Look up a billing operation by order and operation IDs.

use crate::orders::domain::{BillingOperation, BillingOperationId, OrderId};
use crate::orders::ports::BillingRepository;
use crate::orders::usecase::OrdersError;
use std::sync::Arc;

/// Find a payment or refund belonging to an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GetBillingOperationQuery {
    pub order_id: OrderId,
    pub billing_operation_id: BillingOperationId,
}

/// Reads payment and refund status for a specific order.
pub struct GetBillingOperationQueryHandler {
    pub(crate) billing_repository: Arc<dyn BillingRepository>,
}

impl GetBillingOperationQueryHandler {
    /// Returns NotFound if the operation does not belong to the requested order.
    #[tracing::instrument(name = "OrdersUseCase.get_billing_operation", skip_all, fields(
        order_id = %get_billing_operation_query.order_id,
        operation_id = %get_billing_operation_query.billing_operation_id
    ))]
    pub async fn handle(&self, get_billing_operation_query: GetBillingOperationQuery) -> Result<BillingOperation, OrdersError> {
        self.billing_repository
            .get_billing_operation_by_order_id_and_operation_id(get_billing_operation_query.order_id, get_billing_operation_query.billing_operation_id)
            .await?
            .ok_or(OrdersError::NotFound)
    }
}
