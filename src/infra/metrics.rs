//! Prometheus scrape endpoint.

use super::constants::PROMETHEUS_TEXT_FORMAT;
use std::sync::Arc;

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use prometheus::Registry;
use service_telemetry::metrics::encode_metrics;

use crate::infra::http_errors::ApiError;

/// State for the metrics endpoint.
#[derive(Clone)]
pub struct MetricsState {
    pub registry: Arc<Registry>,
}

/// Encodes the registered metrics as Prometheus text.
pub async fn metrics_handler(State(metrics_state): State<MetricsState>) -> Response {
    match encode_metrics(&metrics_state.registry) {
        Ok(metrics_text) => ([(header::CONTENT_TYPE, PROMETHEUS_TEXT_FORMAT)], metrics_text).into_response(),
        Err(metrics_error) => {
            tracing::error!(error = format!("{metrics_error:#}"), "encode metrics failed");
            ApiError::internal().into_response()
        }
    }
}
