//! Incoming gRPC query headers: id query, W3C traceparent.

use http::HeaderMap;
use opentelemetry::propagation::Extractor;
use uuid::Uuid;

/// Header with id query: take from the client (if it is a UUID) and return in response.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// W3C `traceparent`/`tracestate` from query headers.
pub struct HeaderExtractor<'headers>(pub &'headers HeaderMap);

impl Extractor for HeaderExtractor<'_> {
    fn get(&self, header_key: &str) -> Option<&str> {
        self.0.get(header_key).and_then(|header_value| header_value.to_str().ok())
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(http::HeaderName::as_str).collect()
    }
}

/// The header value is as a string; a non-ASCII value is considered missing.
pub fn parse_header<'headers>(request_headers: &'headers HeaderMap, header_name: &str) -> Option<&'headers str> {
    request_headers.get(header_name).and_then(|header_value| header_value.to_str().ok())
}

/// `x-request-id` client, if it is a UUID.
pub fn parse_request_id(request_headers: &HeaderMap) -> Option<Uuid> {
    parse_header(request_headers, REQUEST_ID_HEADER).and_then(|header_value| Uuid::parse_str(header_value).ok())
}
