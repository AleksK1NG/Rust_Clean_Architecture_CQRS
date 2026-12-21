use super::queries::ID_COLUMN;
use super::queries::{
    CLAIM_NEXT_PENDING_BILLING_OPERATION_SQL, FINISH_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL, GET_BILLING_OPERATION_BY_ORDER_ID_AND_OPERATION_ID_SQL,
    GET_SUCCESSFUL_PAYMENT_ID_BY_ORDER_ID_SQL, INSERT_BILLING_OPERATION_SQL, PAUSE_BILLING_OPERATION_SQL, RESCHEDULE_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL,
};
use crate::orders::domain::{BillingOperation, BillingOperationId, BillingStatus, OrderError, OrderId};
use crate::orders::ports::BillingRepository;
use crate::orders::usecase::OrdersError;
use async_trait::async_trait;
use pg_pool::{DbExecutorExt, DbPool};
use std::sync::Arc;
use uuid::Uuid;

pub struct BillingPgRepository {
    db_pool: Arc<DbPool>,
}

impl BillingPgRepository {
    pub fn new(db_pool: Arc<DbPool>) -> Self {
        Self { db_pool }
    }
}

#[async_trait]
impl BillingRepository for BillingPgRepository {
    async fn insert_billing_operation(&self, billing_operation: &BillingOperation) -> Result<(), OrdersError> {
        let executor = self.db_pool.transaction_executor()?;

        executor
            .execute(
                INSERT_BILLING_OPERATION_SQL,
                &[
                    &billing_operation.id().as_uuid(),
                    &billing_operation.order_id().as_uuid(),
                    &billing_operation.kind().as_str(),
                    &billing_operation.status().as_str(),
                    &billing_operation.payment_id().map(BillingOperationId::as_uuid),
                    &billing_operation.amount().cents(),
                    &billing_operation.currency().as_str(),
                    &billing_operation.order_version().map(|version| version.revision()),
                ],
            )
            .await?;

        Ok(())
    }

    async fn get_billing_operation_by_order_id_and_operation_id(
        &self,
        order_id: OrderId,
        billing_operation_id: BillingOperationId,
    ) -> Result<Option<BillingOperation>, OrdersError> {
        let executor = self.db_pool.executor();

        executor
            .query_opt(
                GET_BILLING_OPERATION_BY_ORDER_ID_AND_OPERATION_ID_SQL,
                &[&order_id.as_uuid(), &billing_operation_id.as_uuid()],
            )
            .await?
            .as_ref()
            .map(BillingOperation::try_from)
            .transpose()
            .map_err(OrdersError::internal)
    }

    async fn get_successful_payment_id_by_order_id(&self, order_id: OrderId) -> Result<Option<BillingOperationId>, OrdersError> {
        let executor = self.db_pool.executor();

        let payment_row = executor.query_opt(GET_SUCCESSFUL_PAYMENT_ID_BY_ORDER_ID_SQL, &[&order_id.as_uuid()]).await?;

        Ok(payment_row.map(|payment_row| payment_row.try_get::<_, Uuid>(ID_COLUMN).map(BillingOperationId::from)).transpose()?)
    }

    async fn claim_next_pending_billing_operation(&self, lock_id: Uuid, lock_ms: i64) -> Result<Option<BillingOperation>, OrdersError> {
        let executor = self.db_pool.transaction_executor()?;

        let Some(row) = executor.query_opt(CLAIM_NEXT_PENDING_BILLING_OPERATION_SQL, &[&lock_id, &lock_ms]).await? else {
            return Ok(None);
        };

        let operation_id = row.try_get::<_, Uuid>(ID_COLUMN)?.into();

        BillingOperation::try_from(&row).map(Some).map_err(|cause| {
            if cause.is::<OrderError>() {
                return OrdersError::InvalidStoredBillingOperation { operation_id, cause };
            }

            OrdersError::internal(cause)
        })
    }

    async fn pause_billing_operation(&self, billing_operation_id: BillingOperationId, lock_id: Uuid) -> Result<(), OrdersError> {
        let executor = self.db_pool.transaction_executor()?;

        executor.execute(PAUSE_BILLING_OPERATION_SQL, &[&billing_operation_id.as_uuid(), &lock_id]).await?;

        Ok(())
    }

    async fn finish_billing_operation_by_id_and_lock_id(
        &self,
        billing_operation_id: BillingOperationId,
        lock_id: Uuid,
        billing_status: BillingStatus,
    ) -> Result<bool, OrdersError> {
        let executor = self.db_pool.transaction_executor()?;

        Ok(executor
            .execute(
                FINISH_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL,
                &[&billing_operation_id.as_uuid(), &lock_id, &billing_status.as_str()],
            )
            .await?
            == 1)
    }

    async fn reschedule_billing_operation_by_id_and_lock_id(
        &self,
        billing_operation_id: BillingOperationId,
        lock_id: Uuid,
        retry_ms: i64,
    ) -> Result<bool, OrdersError> {
        let executor = self.db_pool.transaction_executor()?;

        let updated_row_count = executor
            .execute(
                RESCHEDULE_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL,
                &[&billing_operation_id.as_uuid(), &lock_id, &retry_ms],
            )
            .await?;

        Ok(updated_row_count == 1)
    }
}
