use rdkafka::message::{BorrowedMessage, Headers, Message};
use std::collections::HashMap;

use super::constants::{TRACEPARENT_HEADER, TRACESTATE_HEADER};

/// Returns the `header_key` header value as a string, if any.
pub fn find_kafka_header_by_key(kafka_message: &BorrowedMessage<'_>, header_key: &str) -> Option<String> {
    kafka_message
        .headers()?
        .iter()
        .find(|kafka_header| kafka_header.key == header_key)
        .and_then(|kafka_header| kafka_header.value)
        .map(|header_value| String::from_utf8_lossy(header_value).into_owned())
}

/// W3C trace context (`traceparent`, `tracestate`) from the headers of the message; empty if the publisher has not transmitted it.
pub(super) fn find_trace_context(kafka_message: &BorrowedMessage<'_>) -> HashMap<String, String> {
    [TRACEPARENT_HEADER, TRACESTATE_HEADER]
        .into_iter()
        .filter_map(|header_key| find_kafka_header_by_key(kafka_message, header_key).map(|header_value| (header_key.to_owned(), header_value)))
        .collect()
}
