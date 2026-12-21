//! Inbound query headers: query id and track, W3C traceparent.

use axum::http::{HeaderMap, HeaderName};
use opentelemetry::propagation::Extractor;
use uuid::Uuid;

/// Id request: take from the client (if it is a UUID) and return in response.
pub const REQUEST_ID_HEADER: HeaderName = HeaderName::from_static("x-request-id");

/// Trace id response so the client can find the track in Jaeger.
pub const TRACE_ID_HEADER: HeaderName = HeaderName::from_static("x-trace-id");

/// W3C `traceparent`/`tracestate` from query headers.
pub struct HeaderExtractor<'headers>(pub &'headers HeaderMap);

impl Extractor for HeaderExtractor<'_> {
    fn get(&self, header_key: &str) -> Option<&str> {
        self.0.get(header_key).and_then(|header_value| header_value.to_str().ok())
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(HeaderName::as_str).collect()
    }
}

/// `x-request-id` client, if it is a UUID.
pub fn parse_request_id(request_headers: &HeaderMap) -> Option<Uuid> {
    request_headers
        .get(REQUEST_ID_HEADER)
        .and_then(|header_value| header_value.to_str().ok())
        .and_then(|header_value| Uuid::parse_str(header_value).ok())
}
