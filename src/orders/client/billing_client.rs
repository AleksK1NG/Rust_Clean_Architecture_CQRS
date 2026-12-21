//! Payment and refund requests use a stable operation ID.

use super::constants::{BILLING_OPERATIONS_PATH, BILLING_SERVICE};
use crate::orders::domain::{BillingOperationId, OrderId};
use async_trait::async_trait;
use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};

use crate::orders::domain::{BillingKind, BillingOperation, BillingStatus};
use crate::orders::ports::BillingClient;
use crate::orders::usecase::OrdersError;

/// HTTP billing implementation.
pub struct BillingHttpClient {
    http_client: Client,
    operations_url: Url,
}

impl BillingHttpClient {
    /// Builds the base URL for all billing operations.
    pub fn new(http_client: Client, endpoint: &Url) -> anyhow::Result<Self> {
        Ok(Self {
            http_client,
            operations_url: endpoint.join(BILLING_OPERATIONS_PATH)?,
        })
    }

    /// Creates the URL of a single operation.
    fn operation_url(&self, billing_operation_id: BillingOperationId) -> Result<Url, OrdersError> {
        self.operations_url.join(&billing_operation_id.to_string()).map_err(OrdersError::internal)
    }
}

#[derive(Serialize)]
struct SubmitBillingOperationRequest<'a> {
    order_id: OrderId,
    kind: BillingKind,
    payment_id: Option<BillingOperationId>,
    amount: i64,
    currency: &'a str,
}

#[derive(Deserialize)]
struct BillingOperationResponse {
    status: BillingStatus,
}

#[async_trait]
impl BillingClient for BillingHttpClient {
    #[tracing::instrument(name = "BillingClient.get_operation_status", skip_all, fields(operation_id = %billing_operation_id))]
    async fn get_operation_status(&self, billing_operation_id: BillingOperationId) -> Result<Option<BillingStatus>, OrdersError> {
        let billing_http_response = self
            .http_client
            .get(self.operation_url(billing_operation_id)?)
            .send()
            .await
            .map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

        if billing_http_response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }

        let validated_billing_response = billing_http_response.error_for_status().map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

        let billing_response_dto: BillingOperationResponse =
            validated_billing_response.json().await.map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

        Ok(Some(billing_response_dto.status))
    }

    #[tracing::instrument(name = "BillingClient.submit_operation", skip_all, fields(operation_id = %billing_operation.id()))]
    async fn submit_operation(&self, billing_operation: &BillingOperation) -> Result<BillingStatus, OrdersError> {
        let submit_billing_request_dto = SubmitBillingOperationRequest {
            order_id: billing_operation.order_id(),
            kind: billing_operation.kind(),
            payment_id: billing_operation.payment_id(),
            amount: billing_operation.amount().cents(),
            currency: billing_operation.currency().as_str(),
        };

        let billing_http_response = self
            .http_client
            .put(self.operation_url(billing_operation.id())?)
            .json(&submit_billing_request_dto)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

        let billing_response_dto: BillingOperationResponse =
            billing_http_response.json().await.map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

        Ok(billing_response_dto.status)
    }
}
