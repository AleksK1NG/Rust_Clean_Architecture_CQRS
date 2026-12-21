use crate::orders::domain::{BillingOperation, BillingOperationId, BillingStatus};
use crate::orders::usecase::OrdersError;
use async_trait::async_trait;

/// Payment provider with idempotent transaction identifier.
#[async_trait]
pub trait BillingClient: Send + Sync {
    /// Absence means that the provider has not yet seen the identifier.
    async fn get_operation_status(&self, billing_operation_id: BillingOperationId) -> Result<Option<BillingStatus>, OrdersError>;

    /// Creates an operation or returns the result of a previously created operation with the same ID.
    async fn submit_operation(&self, billing_operation: &BillingOperation) -> Result<BillingStatus, OrdersError>;
}
