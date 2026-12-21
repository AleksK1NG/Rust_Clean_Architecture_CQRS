//! Continue the incoming W3C trace and return the trace ID in `x-trace-id`.

use axum::{
    extract::{Request, State},
    http::HeaderValue,
    middleware::Next,
    response::Response,
};
use opentelemetry::{global, trace::TraceContextExt};
use tracing::{Instrument, Span, field::Empty};
use tracing_opentelemetry::OpenTelemetrySpanExt;

use crate::{
    http_layers::utils::matched_route::matched_route,
    request_headers::{HeaderExtractor, TRACE_ID_HEADER},
};

/// Custom request spans must declare `http.response.status_code`, `trace_id` and `request_id`.
pub type HttpSpanBuilder = fn(&Request, &str) -> Span;

/// Create the server span with the standard HTTP fields.
pub fn build_http_request_span(http_request: &Request, matched_route: &str) -> Span {
    tracing::info_span!(
        "http_request",
        otel.name = format!("{} {matched_route}", http_request.method()),
        otel.kind = "server",
        http.request.method = %http_request.method(),
        http.route = %matched_route,
        http.response.status_code = Empty,
        trace_id = Empty,
        request_id = Empty,
    )
}

/// Opens the server span with standard fields.
pub async fn tracing_middleware(http_request: Request, next_service: Next) -> Response {
    run_request_in_span(build_http_request_span, http_request, next_service).await
}

/// Opens the server span built by the service function; connects via `axum::middleware::from_fn_with_state`.
pub async fn tracing_middleware_with_span_builder(State(span_builder): State<HttpSpanBuilder>, http_request: Request, next_service: Next) -> Response {
    run_request_in_span(span_builder, http_request, next_service).await
}

/// Run the request in the server span and record the status and trace ID.
async fn run_request_in_span(span_builder: HttpSpanBuilder, http_request: Request, next_service: Next) -> Response {
    let matched_route = matched_route(&http_request);
    let request_span = span_builder(&http_request, &matched_route);

    let parent_context = global::get_text_map_propagator(|propagator| propagator.extract(&HeaderExtractor(http_request.headers())));
    // Error is only possible in the already closed span, and this one has just been created.
    let _ = request_span.set_parent(parent_context);

    let span_context = request_span.context().span().span_context().clone();
    let trace_id = span_context.is_valid().then(|| span_context.trace_id().to_string());
    if let Some(trace_id) = &trace_id {
        request_span.record("trace_id", trace_id.as_str());
    }

    let mut http_response = next_service.run(http_request).instrument(request_span.clone()).await;

    request_span.record("http.response.status_code", http_response.status().as_u16());

    if let Some(trace_id_header) = trace_id.and_then(|trace_id| HeaderValue::from_str(&trace_id).ok()) {
        http_response.headers_mut().insert(TRACE_ID_HEADER, trace_id_header);
    }

    http_response
}
