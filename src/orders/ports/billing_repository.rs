use crate::orders::domain::{BillingOperation, BillingOperationId, BillingStatus, OrderId};
use crate::orders::usecase::OrdersError;
use async_trait::async_trait;
use uuid::Uuid;

/// Payment and refund repository.
#[async_trait]
pub trait BillingRepository: Send + Sync {
    /// Store the pending operation together with the order transition.
    async fn insert_billing_operation(&self, billing_operation: &BillingOperation) -> Result<(), OrdersError>;

    /// Return the operation only if it belongs to the specified order.
    async fn get_billing_operation_by_order_id_and_operation_id(
        &self,
        order_id: OrderId,
        billing_operation_id: BillingOperationId,
    ) -> Result<Option<BillingOperation>, OrdersError>;

    /// Find the original charge to reference when issuing a refund.
    async fn get_successful_payment_id_by_order_id(&self, order_id: OrderId) -> Result<Option<BillingOperationId>, OrdersError>;

    /// Reserve one due operation for this worker until the claim expires.
    async fn claim_next_pending_billing_operation(&self, lock_id: Uuid, lock_ms: i64) -> Result<Option<BillingOperation>, OrdersError>;

    /// Stop automatic retries until the inconsistent operation is reviewed.
    async fn pause_billing_operation(&self, billing_operation_id: BillingOperationId, lock_id: Uuid) -> Result<(), OrdersError>;

    /// Record the final status and return false if the worker has lost its claim.
    async fn finish_billing_operation_by_id_and_lock_id(
        &self,
        billing_operation_id: BillingOperationId,
        lock_id: Uuid,
        billing_status: BillingStatus,
    ) -> Result<bool, OrdersError>;

    /// Returns false when another worker has taken ownership or completed the operation.
    async fn reschedule_billing_operation_by_id_and_lock_id(
        &self,
        billing_operation_id: BillingOperationId,
        lock_id: Uuid,
        retry_ms: i64,
    ) -> Result<bool, OrdersError>;
}
