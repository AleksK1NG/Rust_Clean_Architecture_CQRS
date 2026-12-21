mod reconcile_billing_operation;

use crate::orders::ports::{BillingClient, BillingRepository, OrdersRepository};
use crate::outbox::repository_traits::OutboxRepository;
use pg_pool::DbPool;
pub use reconcile_billing_operation::BillingReconciliation;

use std::sync::Arc;

/// Reconciles pending payments and refunds without holding a connection across HTTP.
pub struct BillingReconciler {
    pub(crate) db_pool: Arc<DbPool>,
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) billing_repository: Arc<dyn BillingRepository>,
    pub(crate) outbox_repository: Arc<dyn OutboxRepository>,
    pub(crate) billing_client: Arc<dyn BillingClient>,
    pub(crate) lock_ms: i64,
    pub(crate) retry_ms: i64,
}
