use crate::test_constants::{
    CODE_FIELD, COMMENT_NOT_FOUND, CONTENT_TYPE_HEADER, ERROR_FIELD, EXPECTED_NOT_FOUND_CODE, JSON_CONTENT_TYPE, ORDERS_PATH, PATH_FIELD, REQUEST_ID,
    REQUEST_ID_HEADER,
};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderValue, Request, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tower::ServiceExt;

use super::{ApiError, error_envelope_middleware};

/// Hendler, giving the error with `x-request-id`, as after `async_context_middleware`.
async fn failing_handler() -> Response {
    let mut error_response = ApiError::new(StatusCode::NOT_FOUND, EXPECTED_NOT_FOUND_CODE, COMMENT_NOT_FOUND).into_response();
    error_response.headers_mut().insert(REQUEST_ID_HEADER, HeaderValue::from_static(REQUEST_ID));

    error_response
}

#[tokio::test]
async fn envelope_keeps_original_headers() {
    let http_router = Router::new().route(ORDERS_PATH, get(failing_handler)).layer(middleware::from_fn(error_envelope_middleware));

    let error_response = http_router.oneshot(Request::get(ORDERS_PATH).body(Body::empty()).unwrap()).await.unwrap();

    assert_eq!(error_response.status(), StatusCode::NOT_FOUND);
    assert_eq!(error_response.headers().get(REQUEST_ID_HEADER).unwrap(), REQUEST_ID);
    assert_eq!(error_response.headers().get(CONTENT_TYPE_HEADER).unwrap(), JSON_CONTENT_TYPE);

    let response_body = to_bytes(error_response.into_body(), usize::MAX).await.unwrap();
    let response_body: serde_json::Value = serde_json::from_slice(&response_body).unwrap();

    assert_eq!(response_body[PATH_FIELD], ORDERS_PATH);
    assert_eq!(response_body[ERROR_FIELD][CODE_FIELD], EXPECTED_NOT_FOUND_CODE);
}
