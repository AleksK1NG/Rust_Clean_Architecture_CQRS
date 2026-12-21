use crate::orders::domain::{BillingOperation, OrderId};
use crate::orders::ports::{BillingRepository, OrdersRepository};
use crate::orders::usecase::OrdersError;
use crate::orders::usecase::events::OrderOutboxEvent;
use crate::outbox::repository_traits::OutboxRepository;
use pg_pool::{DbPool, transaction_context};
use std::sync::Arc;

/// Request payment for a confirmed order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayOrderCommand {
    pub order_id: OrderId,
}

/// Records payment requests for asynchronous processing.
pub struct PayOrderCommandHandler {
    pub(crate) db_pool: Arc<DbPool>,
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) billing_repository: Arc<dyn BillingRepository>,
    pub(crate) outbox_repository: Arc<dyn OutboxRepository>,
}

impl PayOrderCommandHandler {
    /// Queues the full payment and records the pending order state and event in one transaction.
    #[tracing::instrument(name = "OrdersUseCase.pay_order", skip_all, fields(order_id = %pay_order_command.order_id))]
    #[transaction_context]
    pub async fn handle(&self, pay_order_command: PayOrderCommand) -> Result<BillingOperation, OrdersError> {
        let tx = self.db_pool.start_transaction().await?;

        let Some(mut order) = self.orders_repository.get_order_by_id_for_update(pay_order_command.order_id).await? else {
            tx.rollback().await?;

            return Err(OrdersError::NotFound);
        };

        if let Err(error) = order.request_payment() {
            tx.rollback().await?;

            return Err(error.into());
        }

        let payment_operation = BillingOperation::payment(&order);

        self.billing_repository.insert_billing_operation(&payment_operation).await?;

        self.orders_repository.update_order_status_by_id(&order).await?;

        self.outbox_repository.create_outbox_event(&OrderOutboxEvent::payment_requested(&order)?).await?;

        tx.commit().await?;

        Ok(payment_operation)
    }
}
