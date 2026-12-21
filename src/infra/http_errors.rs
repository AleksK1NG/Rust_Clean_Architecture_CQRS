//! HTTP extractors and the shared JSON error envelope.

use super::constants::{
    DEADLINE_EXCEEDED_CODE, HTTP_ERROR_CODE, INTERNAL_ERROR_CODE, INTERNAL_ERROR_MESSAGE, INVALID_JSON_CODE, INVALID_PATH_CODE, INVALID_QUERY_CODE,
    METHOD_NOT_ALLOWED_CODE, NOT_FOUND_CODE, UNKNOWN_ERROR_MESSAGE,
};
use axum::Json;
use axum::body::HttpBody;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, OriginalUri, Request};
use axum::http::StatusCode;
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;

/// HTTP status, machine-readable code and public message.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    /// Creates an arbitrary status error.
    pub fn new(http_status: StatusCode, error_code: &'static str, error_message: impl Into<String>) -> Self {
        Self {
            status: http_status,
            code: error_code,
            message: error_message.into(),
        }
    }

    /// Hide internal diagnostics from API clients.
    pub fn internal() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, INTERNAL_ERROR_CODE, INTERNAL_ERROR_MESSAGE)
    }

    /// Map an empty framework response to a public error.
    fn from_status(http_status: StatusCode) -> Self {
        let error_code = match http_status {
            StatusCode::NOT_FOUND => NOT_FOUND_CODE,
            StatusCode::METHOD_NOT_ALLOWED => METHOD_NOT_ALLOWED_CODE,
            StatusCode::GATEWAY_TIMEOUT => DEADLINE_EXCEEDED_CODE,
            StatusCode::INTERNAL_SERVER_ERROR => INTERNAL_ERROR_CODE,
            _ => HTTP_ERROR_CODE,
        };

        Self::new(
            http_status,
            error_code,
            http_status.canonical_reason().unwrap_or(UNKNOWN_ERROR_MESSAGE).to_lowercase(),
        )
    }
}

/// JSON envelope returned for an HTTP error.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    /// URL path of the failed request.
    #[schema(example = "/api/v1/orders")]
    pub path: String,
    /// HTTP response status.
    #[schema(example = 400)]
    pub status: u16,
    /// Time of the error response in UTC, formatted as RFC 3339.
    pub timestamp: DateTime<Utc>,
    /// Machine-readable error code and a message describing the failure.
    pub error: ErrorBody,
}

/// Details of the failure.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorBody {
    /// Machine-readable error code, such as `validation_error`, `not_found`, or `invalid_json`.
    #[schema(example = "not_found")]
    pub code: &'static str,
    /// A human-readable description.
    pub message: String,
}

/// Defer rendering until [`error_envelope_middleware`] has the request path.
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error_response = self.status.into_response();
        error_response.extensions_mut().insert(self);

        error_response
    }
}

/// Wrap application errors and empty framework errors. Keep existing response bodies intact.
pub async fn error_envelope_middleware(OriginalUri(request_uri): OriginalUri, http_request: Request, next_service: Next) -> Response {
    let mut http_response = next_service.run(http_request).await;

    if let Some(api_error) = http_response.extensions_mut().remove::<ApiError>() {
        return render_error_preserving_headers(request_uri.path(), api_error, http_response);
    }

    let http_status = http_response.status();

    // Provide a standard error body only for empty 4xx and 5xx responses.
    let is_empty_error = (http_status.is_client_error() || http_status.is_server_error()) && http_response.body().size_hint().exact() == Some(0);
    if is_empty_error {
        return render_error_preserving_headers(request_uri.path(), ApiError::from_status(http_status), http_response);
    }

    http_response
}

/// Preserve headers such as `x-request-id` and let the JSON body set its own length and content type.
fn render_error_preserving_headers(path: &str, api_error: ApiError, original_response: Response) -> Response {
    let (original_parts, _) = original_response.into_parts();
    let mut original_headers = original_parts.headers;
    original_headers.remove(CONTENT_TYPE);
    original_headers.remove(CONTENT_LENGTH);

    let mut error_response = render_error_response(path, api_error);
    error_response.headers_mut().extend(original_headers);

    error_response
}

/// Include the request path and current UTC timestamp.
fn render_error_response(path: &str, api_error: ApiError) -> Response {
    let error_body = ErrorResponse {
        path: path.to_owned(),
        status: api_error.status.as_u16(),
        timestamp: Utc::now(),
        error: ErrorBody {
            code: api_error.code,
            message: api_error.message,
        },
    };

    (api_error.status, Json(error_body)).into_response()
}

impl From<JsonRejection> for ApiError {
    fn from(extractor_rejection: JsonRejection) -> Self {
        Self::new(StatusCode::BAD_REQUEST, INVALID_JSON_CODE, extractor_rejection.body_text())
    }
}

impl From<PathRejection> for ApiError {
    fn from(extractor_rejection: PathRejection) -> Self {
        Self::new(StatusCode::BAD_REQUEST, INVALID_PATH_CODE, extractor_rejection.body_text())
    }
}

impl From<QueryRejection> for ApiError {
    fn from(extractor_rejection: QueryRejection) -> Self {
        Self::new(StatusCode::BAD_REQUEST, INVALID_QUERY_CODE, extractor_rejection.body_text())
    }
}

/// Reject malformed JSON with `invalid_json`.
#[derive(Debug, FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub struct ApiJson<T>(pub T);

/// Reject invalid path parameters with `invalid_path`.
#[derive(Debug, FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(ApiError))]
pub struct ApiPath<T>(pub T);

/// Reject invalid query parameters with `invalid_query`.
#[derive(Debug, FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(ApiError))]
pub struct ApiQuery<T>(pub T);

#[cfg(test)]
#[path = "../../tests/unit/http_errors.rs"]
mod tests;
