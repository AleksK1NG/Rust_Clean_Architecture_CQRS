//! Log withdrawal layer.

use std::io::IsTerminal;

use tracing::Subscriber;
use tracing_subscriber::{Layer, fmt::writer::BoxMakeWriter, registry::LookupSpan};

use crate::config::{LogFormat, LoggingConfig};

/// JSON writes the fields of all open spans (`spans`) to search for in Loki.
pub(crate) fn build_fmt_layer<S>(logging_config: &LoggingConfig, log_writer: BoxMakeWriter) -> Box<dyn Layer<S> + Send + Sync>
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_thread_names(logging_config.thread_fields)
        .with_thread_ids(logging_config.thread_fields)
        .with_file(logging_config.source_location)
        .with_line_number(logging_config.source_location)
        .with_writer(log_writer);

    match logging_config.format {
        LogFormat::Json => fmt_layer.json().flatten_event(true).with_current_span(false).with_span_list(true).boxed(),
        LogFormat::Text => fmt_layer.with_ansi(std::io::stdout().is_terminal()).boxed(),
    }
}
