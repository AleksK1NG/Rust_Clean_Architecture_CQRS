//! HTTP metrics per request: counter, duration, requests in processing.

use std::{sync::Arc, time::Instant};

use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};

use crate::{http_layers::utils::matched_route::matched_route, http_metrics::HttpMetrics};

/// Considers the request by method, route pattern and status.
pub async fn prometheus_middleware(State(http_metrics): State<Arc<HttpMetrics>>, http_request: Request, next_service: Next) -> Response {
    let http_method = http_request.method().clone();
    let matched_route = matched_route(&http_request);

    let started_at = Instant::now();
    let _in_flight_guard = http_metrics.track_in_flight_request();

    let http_response = next_service.run(http_request).await;

    http_metrics.observe_request(
        http_method.as_str(),
        &matched_route,
        http_response.status().as_u16(),
        started_at.elapsed().as_secs_f64(),
    );

    http_response
}
