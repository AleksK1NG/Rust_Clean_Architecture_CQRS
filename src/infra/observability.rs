//! Propagate trace context through Kafka and record failures on the current span.

use std::collections::HashMap;
use std::fmt::Display;

use opentelemetry::global;
use opentelemetry::trace::Status;
use tracing_opentelemetry::OpenTelemetrySpanExt;

/// Capture the current span’s W3C trace headers for the outbox or a Kafka record.
pub fn current_trace_context() -> HashMap<String, String> {
    let mut trace_context = HashMap::new();
    let span_context = tracing::Span::current().context();
    global::get_text_map_propagator(|propagator| propagator.inject_context(&span_context, &mut trace_context));

    trace_context
}

/// Extract the parent context from the stored W3C trace headers.
/// Without a valid parent, the receiving span starts a new trace.
pub fn extract_trace_context(trace_context: &HashMap<String, String>) -> opentelemetry::Context {
    global::get_text_map_propagator(|propagator| propagator.extract(trace_context))
}

/// Record an error on the current span while avoiding duplicate log entries.
pub trait SpanErrExt: Sized {
    /// Mark the span as failed without logging an expected error.
    fn record_span_err(self, error_message: &'static str) -> Self;

    /// Log the underlying failure and its cause chain.
    fn log_span_err(self, error_message: &'static str) -> Self;
}

impl<T, E: Display> SpanErrExt for Result<T, E> {
    fn record_span_err(self, error_message: &'static str) -> Self {
        if self.is_err() {
            tracing::Span::current().set_status(Status::error(error_message));
        }

        self
    }

    fn log_span_err(self, error_message: &'static str) -> Self {
        if let Err(telemetry_error) = &self {
            tracing::error!(error = format!("{telemetry_error:#}"), "{error_message}");
        }

        self
    }
}
