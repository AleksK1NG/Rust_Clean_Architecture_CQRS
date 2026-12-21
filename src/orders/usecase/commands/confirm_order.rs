use crate::orders::domain::{Order, OrderId};
use crate::orders::ports::OrdersRepository;
use crate::orders::usecase::OrdersError;
use crate::orders::usecase::events::OrderOutboxEvent;
use crate::outbox::repository_traits::OutboxRepository;
use pg_pool::{DbPool, transaction_context};
use std::sync::Arc;

/// Confirm a newly created order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfirmOrderCommand {
    pub order_id: OrderId,
}

/// Confirms orders under a row lock.
pub struct ConfirmOrderCommandHandler {
    pub(crate) db_pool: Arc<DbPool>,
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) outbox_repository: Arc<dyn OutboxRepository>,
}

impl ConfirmOrderCommandHandler {
    /// Locks the order and records confirmation and its event in one transaction.
    #[tracing::instrument(name = "OrdersUseCase.confirm_order", skip_all, fields(order_id = %confirm_order_command.order_id))]
    #[transaction_context]
    pub async fn handle(&self, confirm_order_command: ConfirmOrderCommand) -> Result<Order, OrdersError> {
        let tx = self.db_pool.start_transaction().await?;

        let Some(mut order) = self.orders_repository.get_order_by_id_for_update(confirm_order_command.order_id).await? else {
            tx.rollback().await?;

            return Err(OrdersError::NotFound);
        };

        if let Err(error) = order.confirm() {
            tx.rollback().await?;

            return Err(error.into());
        }

        self.orders_repository.update_order_status_by_id(&order).await?;

        self.outbox_repository.create_outbox_event(&OrderOutboxEvent::confirmed(&order)?).await?;

        tx.commit().await?;

        Ok(order)
    }
}
