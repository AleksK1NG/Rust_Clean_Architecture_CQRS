//! Access log: One structured string per request within span `http_request`.

use std::time::Instant;

use axum::{extract::Request, middleware::Next, response::Response};

use crate::http_layers::utils::matched_route::matched_route;

/// Writes a line for a query; level - by status class.
pub async fn request_logger_middleware(http_request: Request, next_service: Next) -> Response {
    let http_method = http_request.method().clone();
    let matched_route = matched_route(&http_request);
    let path = http_request.uri().path().to_owned();

    let started_at = Instant::now();

    let http_response = next_service.run(http_request).await;

    let http_status = http_response.status().as_u16();
    let latency_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);

    match http_status {
        500.. => tracing::error!(method = %http_method, route = %matched_route, %path, status = http_status, latency_ms, "http request"),
        400..=499 => tracing::warn!(method = %http_method, route = %matched_route, %path, status = http_status, latency_ms, "http request"),
        _ => tracing::info!(method = %http_method, route = %matched_route, %path, status = http_status, latency_ms, "http request"),
    }

    http_response
}
