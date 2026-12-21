//! Service entry point: config → telemetry → [`App`] → flush tracks.

// Warn about unwrap() calls that can panic on None or Err.
#![warn(clippy::unwrap_used)]
// Warn about expect() calls that panic with a custom message.
#![warn(clippy::expect_used)]
// Flag discarded results such as let _ = ... on a database write.
#![warn(clippy::let_underscore_must_use)]

use orders_service::app::App;
use orders_service::config::load_config;
use orders_service::infra::constants::SERVICE_NAME;
use service_telemetry::observability::init_telemetry_with_guard;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let app_config = match load_config() {
        Ok(app_config) => app_config,
        #[expect(clippy::print_stderr, reason = "Telemetry is unavailable during startup failure")]
        Err(startup_error) => {
            eprintln!("failed to load config: {startup_error:#}");
            return ExitCode::FAILURE;
        }
    };

    let service_telemetry = match init_telemetry_with_guard(&app_config.otel, &app_config.logging, &app_config.service.telemetry_config(), SERVICE_NAME) {
        Ok(service_telemetry) => service_telemetry,
        #[expect(clippy::print_stderr, reason = "Telemetry is unavailable during startup failure")]
        Err(startup_error) => {
            eprintln!("failed to init telemetry: {startup_error:#}");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!(
        service = SERVICE_NAME,
        http_addr = %app_config.http.addr,
        log_format = ?app_config.logging.format,
        tracing_enabled = app_config.otel.enabled,
        trace_sample_ratio = app_config.otel.sample_ratio,
        "service configured"
    );

    let exit_code = match App::new(app_config).run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(service_error) => {
            tracing::error!(error = format!("{service_error:#}"), "service failed");
            ExitCode::FAILURE
        }
    };

    service_telemetry.shutdown();

    exit_code
}
