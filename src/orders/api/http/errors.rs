use super::constants::{DEPENDENCY_UNAVAILABLE_CODE, INVALID_TRANSITION_CODE, PRODUCT_UNAVAILABLE_CODE, VALIDATION_ERROR_CODE};
use crate::infra::constants::NOT_FOUND_CODE;
use crate::infra::http_errors::ApiError;
use crate::orders::domain::OrderError;
use crate::orders::usecase::OrdersError;
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};

impl IntoResponse for OrdersError {
    fn into_response(self) -> Response {
        let api_error = match self {
            Self::Invalid(error_message) => ApiError::new(StatusCode::BAD_REQUEST, VALIDATION_ERROR_CODE, error_message),
            Self::NotFound => ApiError::new(StatusCode::NOT_FOUND, NOT_FOUND_CODE, self.to_string()),
            Self::Domain(OrderError::InvalidTransition) => ApiError::new(StatusCode::CONFLICT, INVALID_TRANSITION_CODE, self.to_string()),
            Self::Domain(OrderError::ProductUnavailable) => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, PRODUCT_UNAVAILABLE_CODE, self.to_string()),
            Self::Dependency {
                cause: ref error_cause,
                service: service_name,
            } => {
                tracing::warn!(service = service_name, error = ?error_cause, "orders dependency request failed");
                ApiError::new(StatusCode::SERVICE_UNAVAILABLE, DEPENDENCY_UNAVAILABLE_CODE, self.to_string())
            }
            Self::Domain(OrderError::TotalOverflow) => ApiError::new(StatusCode::BAD_REQUEST, VALIDATION_ERROR_CODE, self.to_string()),
            Self::Domain(error @ (OrderError::StaleBillingOperation | OrderError::VersionOverflow | OrderError::InvalidSnapshot)) => {
                tracing::error!(?error, "invalid order state");
                ApiError::internal()
            }
            Self::InvalidStoredBillingOperation { cause: error, .. } | Self::InvalidStoredOrder(error) | Self::Internal(error) => {
                tracing::error!(error = ?error, "orders request failed");
                ApiError::internal()
            }
        };

        api_error.into_response()
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/orders/http_errors.rs"]
mod tests;
