use crate::orders::domain::{Order, OrderId};
use crate::orders::ports::OrdersRepository;
use crate::orders::usecase::OrdersError;
use crate::orders::usecase::events::OrderOutboxEvent;
use crate::outbox::repository_traits::OutboxRepository;
use pg_pool::{DbPool, transaction_context};
use std::sync::Arc;

/// Complete a paid order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompleteOrderCommand {
    pub order_id: OrderId,
}

/// Completes paid orders under a row lock.
pub struct CompleteOrderCommandHandler {
    pub(crate) db_pool: Arc<DbPool>,
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) outbox_repository: Arc<dyn OutboxRepository>,
}

impl CompleteOrderCommandHandler {
    /// Locks the paid order and commits its completion together with the event.
    #[tracing::instrument(name = "OrdersUseCase.complete_order", skip_all, fields(order_id = %complete_order_command.order_id))]
    #[transaction_context]
    pub async fn handle(&self, complete_order_command: CompleteOrderCommand) -> Result<Order, OrdersError> {
        let tx = self.db_pool.start_transaction().await?;

        let Some(mut order) = self.orders_repository.get_order_by_id_for_update(complete_order_command.order_id).await? else {
            tx.rollback().await?;

            return Err(OrdersError::NotFound);
        };

        if let Err(error) = order.complete() {
            tx.rollback().await?;

            return Err(error.into());
        }

        self.orders_repository.update_order_status_by_id(&order).await?;

        self.outbox_repository.create_outbox_event(&OrderOutboxEvent::completed(&order)?).await?;

        tx.commit().await?;

        Ok(order)
    }
}
