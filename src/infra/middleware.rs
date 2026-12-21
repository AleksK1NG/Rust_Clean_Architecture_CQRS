//! Request context, cancellation and route exclusions for HTTP logs and metrics.

use super::constants::{DEADLINE_EXCEEDED_CODE, DEADLINE_EXCEEDED_MESSAGE, HTTP_METRICS_IGNORED_ROUTES, REQUEST_CANCELLED_CODE, REQUEST_CANCELLED_MESSAGE};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use opentelemetry::trace::TraceContextExt;
use service_telemetry::http_layers::prometheus_middleware::prometheus_middleware;
use service_telemetry::http_layers::request_logger_middleware::request_logger_middleware as log_http_request;
use service_telemetry::http_metrics::HttpMetrics;
use service_telemetry::request_headers::{REQUEST_ID_HEADER, parse_request_id};
use tokio_async_context::{AsyncContext, StopReason, Uuid};
use tokio_util::sync::CancellationToken;
use tracing_opentelemetry::OpenTelemetrySpanExt;

use crate::infra::http_errors::ApiError;

/// Settings for [`async_context_middleware`].
#[derive(Clone)]
pub struct AsyncContextSettings {
    /// Maximum request duration.
    pub request_timeout: Duration,
    /// Cancel outstanding requests after the graceful shutdown window.
    pub requests_cancel: CancellationToken,
}

/// Propagate the request ID and trace context. Return 504 on deadline expiry and 503 on cancellation.
pub async fn async_context_middleware(State(async_context_settings): State<AsyncContextSettings>, mut http_request: Request, next_service: Next) -> Response {
    let request_id = parse_request_id(http_request.headers()).unwrap_or_else(Uuid::new_v4);

    let current_span = tracing::Span::current();
    let mut async_context = AsyncContext::from_request_id(request_id).with_timeout(async_context_settings.request_timeout);

    let span_context = current_span.context().span().span_context().clone();
    if span_context.is_valid() {
        async_context = async_context.with_trace_id(span_context.trace_id().to_string());
    }

    // Cancel child tasks when the request future is dropped.
    let _cancel_on_drop = async_context.cancellation().drop_guard();
    http_request.extensions_mut().insert(async_context.clone());

    current_span.record("request_id", tracing::field::display(request_id));

    let handle_request = next_service.run(http_request);

    let request_result = tokio::select! {
        biased;

        () = async_context_settings.requests_cancel.cancelled() => {
            async_context.cancel();

            Err(StopReason::Cancelled)
        }

        request_result = async_context.run_with_timeout(handle_request) => request_result,
    };

    let mut http_response = match request_result {
        Ok(http_response) => http_response,
        Err(StopReason::DeadlineExceeded) => ApiError::new(StatusCode::GATEWAY_TIMEOUT, DEADLINE_EXCEEDED_CODE, DEADLINE_EXCEEDED_MESSAGE).into_response(),
        Err(_) => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, REQUEST_CANCELLED_CODE, REQUEST_CANCELLED_MESSAGE).into_response(),
    };

    if let Ok(request_id_header) = HeaderValue::from_str(&request_id.to_string()) {
        http_response.headers_mut().insert(REQUEST_ID_HEADER, request_id_header);
    }

    http_response
}

/// Skip service routes when recording HTTP metrics.
pub async fn http_metrics_middleware(State(http_metrics): State<Arc<HttpMetrics>>, http_request: Request, next_service: Next) -> Response {
    let is_ignored_route = http_request
        .extensions()
        .get::<MatchedPath>()
        .is_some_and(|matched_path| HTTP_METRICS_IGNORED_ROUTES.contains(&matched_path.as_str()));
    if is_ignored_route {
        return next_service.run(http_request).await;
    }

    prometheus_middleware(State(http_metrics), http_request, next_service).await
}

/// Log one entry per request except for explicitly ignored paths.
pub async fn request_logger_middleware(State(ignored_paths): State<Arc<[String]>>, http_request: Request, next_service: Next) -> Response {
    let is_ignored_path = ignored_paths.iter().any(|ignored_path| ignored_path == http_request.uri().path());
    if is_ignored_path {
        return next_service.run(http_request).await;
    }

    log_http_request(http_request, next_service).await
}
