//! The context of the request (`tokio-async-context`): request_id, trace_id, deadline, cancellation when the client leaves.

use axum::{
    extract::{Request, State},
    http::{HeaderValue, StatusCode},
    middleware::Next,
    response::Response,
};
use opentelemetry::trace::TraceContextExt;
use tokio_async_context::{AsyncContext, StopReason};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::{
    http_layers::{async_context_settings::AsyncContextSettings, utils::stop_response::stop_response},
    request_headers::{REQUEST_ID_HEADER, parse_request_id},
};

/// Run the request in a task-local context with a deadline and trace ID.
///
/// Incoming `x-request-id` is used if it is a UUID. Upon expiration of the deadline - 504, on cancellation - 503.
/// `x-request-id` returns in every response. The query Span must declare the `request_id` field.
pub async fn async_context_middleware(State(context_settings): State<AsyncContextSettings>, http_request: Request, next_service: Next) -> Response {
    let request_id = parse_request_id(http_request.headers()).unwrap_or_else(Uuid::new_v4);

    let current_span = tracing::Span::current();
    let mut async_context = AsyncContext::from_request_id(request_id).with_timeout(context_settings.request_timeout);

    let span_context = current_span.context().span().span_context().clone();
    if span_context.is_valid() {
        async_context = async_context.with_trace_id(span_context.trace_id().to_string());
    }

    if let Some(context_enricher) = context_settings.context_enricher {
        async_context = context_enricher(http_request.headers(), async_context);
    }

    current_span.record("request_id", tracing::field::display(request_id));

    // Cancel child tasks if the request future is dropped.
    let _cancel_on_drop = async_context.cancellation().drop_guard();

    let handle_request = next_service.run(http_request);

    let mut http_response = match async_context.run_with_timeout(handle_request).await {
        Ok(http_response) => http_response,
        Err(StopReason::DeadlineExceeded) => stop_response(StatusCode::GATEWAY_TIMEOUT, "DEADLINE_EXCEEDED", "request deadline exceeded"),
        Err(_) => stop_response(StatusCode::SERVICE_UNAVAILABLE, "REQUEST_CANCELLED", "request cancelled"),
    };

    if let Ok(request_id_header) = HeaderValue::from_str(&request_id.to_string()) {
        http_response.headers_mut().insert(REQUEST_ID_HEADER, request_id_header);
    }

    http_response
}
