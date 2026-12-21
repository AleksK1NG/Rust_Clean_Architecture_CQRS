use super::BillingReconciler;
use crate::orders::domain::{BillingOperation, BillingStatus};
use crate::orders::usecase::OrdersError;
use crate::orders::usecase::constants::MANUAL_RECONCILIATION_MESSAGE;
use crate::orders::usecase::events::OrderOutboxEvent;
use pg_pool::transaction_context;
use uuid::Uuid;

struct ClaimedBillingOperation {
    operation: BillingOperation,
    lock_id: Uuid,
}

/// Outcome of one billing reconciliation pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingReconciliation {
    Idle,
    Rescheduled,
    Settled,
    Superseded,
}

impl BillingReconciler {
    /// Reconcile one due payment or refund with the provider. Return Idle if none is ready.
    /// Retry an unknown outcome later and apply a final result only to the matching order revision.
    #[tracing::instrument(name = "OrdersUseCase.reconcile_billing_operation", skip_all)]
    #[transaction_context]
    pub async fn reconcile_next_pending_billing_operation(&self) -> Result<BillingReconciliation, OrdersError> {
        let Some(claimed_billing_operation) = self.claim_next_pending_billing_operation().await? else {
            return Ok(BillingReconciliation::Idle);
        };

        let billing_status = match self.get_billing_status_or_submit_operation(&claimed_billing_operation.operation).await {
            Ok(billing_status) => billing_status,
            Err(error) => {
                tracing::warn!(operation_id = %claimed_billing_operation.operation.id(), error = ?error, "billing outcome unknown");
                BillingStatus::Pending
            }
        };

        match billing_status {
            BillingStatus::Pending => self.reschedule_billing_operation(claimed_billing_operation).await,
            BillingStatus::Succeeded | BillingStatus::Declined => self.settle_billing_operation(claimed_billing_operation, billing_status).await,
        }
    }

    /// Claim one due operation and validate its order before contacting the provider.
    async fn claim_next_pending_billing_operation(&self) -> Result<Option<ClaimedBillingOperation>, OrdersError> {
        let lock_id = Uuid::now_v7();

        let tx = self.db_pool.start_transaction().await?;

        let billing_operation = match self.billing_repository.claim_next_pending_billing_operation(lock_id, self.lock_ms).await {
            Ok(Some(operation)) => operation,
            Ok(None) => {
                tx.rollback().await?;

                return Ok(None);
            }
            Err(error @ OrdersError::InvalidStoredBillingOperation { operation_id, .. }) => {
                self.billing_repository.pause_billing_operation(operation_id, lock_id).await?;

                tx.commit().await?;

                tracing::error!(%operation_id, error = ?error, "{MANUAL_RECONCILIATION_MESSAGE}");
                return Err(error);
            }
            Err(error) => return Err(error),
        };

        // Distinguish inconsistent order data from database failures that should release the claim.
        let validation = match self.orders_repository.get_order_by_id(billing_operation.order_id()).await {
            Ok(Some(order)) => order.validate_billing_operation(&billing_operation).map_err(OrdersError::from),
            Ok(None) => {
                tx.rollback().await?;

                return Err(OrdersError::NotFound);
            }
            Err(error @ OrdersError::InvalidStoredOrder(_)) => Err(error),
            Err(error) => return Err(error),
        };

        // Quarantine invalid snapshots without blocking later payments. Database failures roll back the claim.
        if let Err(error) = validation {
            self.billing_repository.pause_billing_operation(billing_operation.id(), lock_id).await?;

            tx.commit().await?;

            tracing::error!(operation_id = %billing_operation.id(), order_id = %billing_operation.order_id(), error = ?error, "{MANUAL_RECONCILIATION_MESSAGE}");
            return Err(error);
        }

        // Release the row lock before contacting the provider.
        tx.commit().await?;

        Ok(Some(ClaimedBillingOperation {
            operation: billing_operation,
            lock_id,
        }))
    }

    /// Submit the operation only when the provider has no record of its ID.
    async fn get_billing_status_or_submit_operation(&self, billing_operation: &BillingOperation) -> Result<BillingStatus, OrdersError> {
        match self.billing_client.get_operation_status(billing_operation.id()).await? {
            Some(billing_status) => Ok(billing_status),
            None => self.billing_client.submit_operation(billing_operation).await,
        }
    }

    /// Defer the next attempt only if this worker still owns the claim.
    async fn reschedule_billing_operation(&self, claimed_billing_operation: ClaimedBillingOperation) -> Result<BillingReconciliation, OrdersError> {
        let tx = self.db_pool.start_transaction().await?;

        let billing_operation_updated = self
            .billing_repository
            .reschedule_billing_operation_by_id_and_lock_id(claimed_billing_operation.operation.id(), claimed_billing_operation.lock_id, self.retry_ms)
            .await?;
        if !billing_operation_updated {
            tx.rollback().await?;

            return Ok(BillingReconciliation::Superseded);
        }

        tx.commit().await?;

        Ok(BillingReconciliation::Rescheduled)
    }

    /// Record the final outcome and update the order and outbox while the claim still belongs to this worker.
    async fn settle_billing_operation(
        &self,
        claimed_billing_operation: ClaimedBillingOperation,
        billing_status: BillingStatus,
    ) -> Result<BillingReconciliation, OrdersError> {
        let billing_operation = claimed_billing_operation.operation;

        let tx = self.db_pool.start_transaction().await?;

        let Some(mut order) = self.orders_repository.get_order_by_id_for_update(billing_operation.order_id()).await? else {
            tx.rollback().await?;

            return Err(OrdersError::NotFound);
        };

        let billing_operation_updated = self
            .billing_repository
            .finish_billing_operation_by_id_and_lock_id(billing_operation.id(), claimed_billing_operation.lock_id, billing_status)
            .await?;
        if !billing_operation_updated {
            tx.rollback().await?;

            return Ok(BillingReconciliation::Superseded);
        }

        let billing_settlement_event = match order.settle_billing(&billing_operation, billing_status) {
            Ok(billing_settlement_event) => billing_settlement_event,
            Err(error) => {
                // Keep the provider's final outcome without applying it to a different revision.
                tx.commit().await?;

                tracing::error!(operation_id = %billing_operation.id(), order_id = %order.id(), status = ?billing_status, %error, "billing result requires manual reconciliation");
                return Err(error.into());
            }
        };

        self.orders_repository.update_order_status_by_id(&order).await?;

        let new_outbox_event = OrderOutboxEvent::from_event_type(&order, billing_settlement_event)?;

        self.outbox_repository.create_outbox_event(&new_outbox_event).await?;

        tx.commit().await?;

        tracing::info!(operation_id = %billing_operation.id(), order_id = %order.id(), status = ?billing_status, "billing operation settled");

        Ok(BillingReconciliation::Settled)
    }
}
