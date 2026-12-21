//! Export tracing spans via OTLP.

use anyhow::Context;
use opentelemetry::{KeyValue, global, trace::TracerProvider};
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::{
    Resource,
    propagation::TraceContextPropagator,
    trace::{Sampler, SdkTracerProvider},
};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{EnvFilter, fmt::writer::BoxMakeWriter, layer::SubscriberExt, util::SubscriberInitExt};

use crate::config::{LoggingConfig, OtelConfig, ServiceConfig};
use crate::utils::fmt_layer::build_fmt_layer;

/// Keeps telemetry active until [`TelemetryGuard::shutdown`].
pub struct TelemetryGuard {
    tracer_provider: Option<SdkTracerProvider>,
    /// Dropping the writer guard flushes buffered logs.
    log_writer_guard: Option<WorkerGuard>,
}

impl TelemetryGuard {
    /// Flush spans before logs so that exporter shutdown errors can still be recorded.
    pub fn shutdown(self) {
        shutdown_telemetry(self.tracer_provider);
        drop(self.log_writer_guard);
    }
}

/// Install tracing and optionally export spans. Shut down the returned provider before exit.
///
/// # Errors
///
/// Disabled log filter, OTLP exporter creation error, subscriber already installed, `logging.non_blocking` enabled:
/// the stream needs a guard from [`init_telemetry_with_guard`].
pub fn init_telemetry(
    otel_config: &OtelConfig,
    logging_config: &LoggingConfig,
    service_config: &ServiceConfig,
    service_name: &'static str,
) -> anyhow::Result<Option<SdkTracerProvider>> {
    anyhow::ensure!(!logging_config.non_blocking, "logging.non_blocking requires init_telemetry_with_guard");

    install_telemetry(otel_config, logging_config, service_config, service_name, BoxMakeWriter::new(std::io::stdout))
}

/// Like [`init_telemetry`], but supports `logging.non_blocking`: the returned guard keeps the log record stream.
///
/// # Errors
///
/// A faulty log filter, an error in creating an OTLP exporter, subscriber has already been installed.
pub fn init_telemetry_with_guard(
    otel_config: &OtelConfig,
    logging_config: &LoggingConfig,
    service_config: &ServiceConfig,
    service_name: &'static str,
) -> anyhow::Result<TelemetryGuard> {
    let (log_writer, log_writer_guard) = if logging_config.non_blocking {
        let (non_blocking_writer, worker_guard) = tracing_appender::non_blocking(std::io::stdout());

        (BoxMakeWriter::new(non_blocking_writer), Some(worker_guard))
    } else {
        (BoxMakeWriter::new(std::io::stdout), None)
    };

    let tracer_provider = install_telemetry(otel_config, logging_config, service_config, service_name, log_writer)?;

    Ok(TelemetryGuard {
        tracer_provider,
        log_writer_guard,
    })
}

/// Puts a global subscriber with log recording in `log_writer`.
fn install_telemetry(
    otel_config: &OtelConfig,
    logging_config: &LoggingConfig,
    service_config: &ServiceConfig,
    service_name: &'static str,
    log_writer: BoxMakeWriter,
) -> anyhow::Result<Option<SdkTracerProvider>> {
    global::set_text_map_propagator(TraceContextPropagator::new());

    let log_filter = EnvFilter::try_new(&logging_config.level).context("parse logging.level")?;

    let tracer_provider = otel_config
        .enabled
        .then(|| build_tracer_provider(otel_config, service_config, service_name))
        .transpose()?;
    let otel_layer = tracer_provider
        .as_ref()
        .map(|tracing_provider| tracing_opentelemetry::layer().with_tracer(tracing_provider.tracer(service_name)));

    tracing_subscriber::registry()
        .with(log_filter)
        .with(build_fmt_layer(logging_config, log_writer))
        .with(otel_layer)
        .try_init()
        .context("install tracing subscriber")?;

    if let Some(tracing_provider) = &tracer_provider {
        global::set_tracer_provider(tracing_provider.clone());
    }

    Ok(tracer_provider)
}

/// Sends spans and closes the tracer provider.
pub fn shutdown_telemetry(tracer_provider: Option<SdkTracerProvider>) {
    // Report failed shutdown only when a tracer provider was installed.
    if let Some(tracing_provider) = tracer_provider
        && let Err(shutdown_error) = tracing_provider.shutdown()
    {
        tracing::error!(error = %shutdown_error, "shutdown tracer provider failed");
    }
}

/// Tracer provider with OTLP-export and sampling from config.
fn build_tracer_provider(otel_config: &OtelConfig, service_config: &ServiceConfig, service_name: &'static str) -> anyhow::Result<SdkTracerProvider> {
    let span_exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_tonic()
        .with_endpoint(&otel_config.endpoint)
        .build()
        .context("build OTLP span exporter")?;

    let service_resource = Resource::builder()
        .with_service_name(service_name)
        .with_attributes(
            [
                KeyValue::new("service.version", service_config.version.clone()),
                KeyValue::new("deployment.environment.name", service_config.environment.clone()),
            ]
            .into_iter()
            .chain(
                service_config
                    .availability_zone
                    .clone()
                    .map(|availability_zone| KeyValue::new("cloud.availability_zone", availability_zone)),
            ),
        )
        .build();

    Ok(SdkTracerProvider::builder()
        .with_batch_exporter(span_exporter)
        .with_resource(service_resource)
        .with_sampler(Sampler::ParentBased(Box::new(Sampler::TraceIdRatioBased(otel_config.sample_ratio))))
        .build())
}
