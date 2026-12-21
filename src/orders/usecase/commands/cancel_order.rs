use super::constants::MISSING_SUCCESSFUL_PAYMENT;
use crate::orders::domain::{BillingOperation, Order, OrderEventType, OrderId};
use crate::orders::ports::{BillingRepository, OrdersRepository};
use crate::orders::usecase::OrdersError;
use crate::orders::usecase::events::OrderOutboxEvent;
use crate::outbox::repository_traits::OutboxRepository;
use pg_pool::{DbPool, transaction_context};
use std::sync::Arc;

/// The result of the cancellation.
#[derive(Debug)]
pub enum CancelOrderResult {
    Cancelled(Order),
    RefundRequested(BillingOperation),
}

/// Cancel an order or request a refund for a paid order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelOrderCommand {
    pub order_id: OrderId,
}

/// Coordinates order cancellation and refund requests.
pub struct CancelOrderCommandHandler {
    pub(crate) db_pool: Arc<DbPool>,
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) billing_repository: Arc<dyn BillingRepository>,
    pub(crate) outbox_repository: Arc<dyn OutboxRepository>,
}

impl CancelOrderCommandHandler {
    /// Cancels unpaid orders immediately or queues a full refund and returns the pending operation.
    #[tracing::instrument(name = "OrdersUseCase.cancel_order", skip_all, fields(order_id = %cancel_order_command.order_id))]
    #[transaction_context]
    pub async fn handle(&self, cancel_order_command: CancelOrderCommand) -> Result<CancelOrderResult, OrdersError> {
        let tx = self.db_pool.start_transaction().await?;

        let Some(mut order) = self.orders_repository.get_order_by_id_for_update(cancel_order_command.order_id).await? else {
            tx.rollback().await?;

            return Err(OrdersError::NotFound);
        };

        let cancellation_event = match order.cancel() {
            Ok(event) => event,
            Err(error) => {
                tx.rollback().await?;

                return Err(error.into());
            }
        };

        self.orders_repository.update_order_status_by_id(&order).await?;

        self.outbox_repository.create_outbox_event(&OrderOutboxEvent::from_event_type(&order, cancellation_event)?).await?;

        let cancel_order_result = if cancellation_event == OrderEventType::RefundRequested {
            let refund_operation = self.request_refund(&order).await?;

            CancelOrderResult::RefundRequested(refund_operation)
        } else {
            CancelOrderResult::Cancelled(order)
        };

        tx.commit().await?;

        Ok(cancel_order_result)
    }

    /// Link the refund to the successful payment in the same transaction as the cancellation request.
    async fn request_refund(&self, order: &Order) -> Result<BillingOperation, OrdersError> {
        let payment_id = self
            .billing_repository
            .get_successful_payment_id_by_order_id(order.id())
            .await?
            .ok_or_else(|| OrdersError::internal(anyhow::anyhow!(MISSING_SUCCESSFUL_PAYMENT)))?;

        let refund_operation = BillingOperation::refund(order, payment_id);

        self.billing_repository.insert_billing_operation(&refund_operation).await?;

        Ok(refund_operation)
    }
}
