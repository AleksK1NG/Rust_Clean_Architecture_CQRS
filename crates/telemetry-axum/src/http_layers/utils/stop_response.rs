//! Responding to a deadline or cancellation request.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

/// The answer to stop the query is in the same envelope as the domain errors.
pub(in crate::http_layers) fn stop_response(http_status: StatusCode, error_code: &'static str, error_message: &'static str) -> Response {
    (http_status, Json(json!({ "error": { "code": error_code, "message": error_message } }))).into_response()
}
