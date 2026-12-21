use super::{HttpMetrics, Router, StatusCode, apply_http_middleware, get};
use crate::test_constants::{
    CONFIG_FILE, CREATE_METRICS_ERROR, ENCODE_METRICS_ERROR, LOAD_SETTINGS_ERROR, LOCK_LOGS_ERROR, LOG_TEXT_ERROR, METRIC_PREFIX, METRICS_TEXT_ERROR,
    REQUEST_ERROR, REQUEST_ID_HEADER, REQUEST_LOG_MESSAGE, RESPONSE_ERROR, SLOW_PATH,
};
use axum::body::Body;
use axum::http::Request;
use prometheus::{Encoder, Registry, TextEncoder};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

#[derive(Default)]
struct AccessLog(Mutex<Vec<u8>>);

impl std::io::Write for &AccessLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect(LOCK_LOGS_ERROR).write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn deadline_and_cancellation_are_logged_and_counted_once() {
    let log_output = Arc::new(AccessLog::default());
    let subscriber = tracing_subscriber::fmt().without_time().with_ansi(false).with_writer(log_output.clone()).finish();
    let _subscriber_guard = tracing::subscriber::set_default(subscriber);

    for expected_status in [StatusCode::GATEWAY_TIMEOUT, StatusCode::SERVICE_UNAVAILABLE] {
        let registry = Registry::new();
        let metrics = Arc::new(HttpMetrics::new(&registry, METRIC_PREFIX).expect(CREATE_METRICS_ERROR));
        let http_config = crate::config::load_config_from(CONFIG_FILE).expect(LOAD_SETTINGS_ERROR).http;
        let cancellation = CancellationToken::new();
        if expected_status == StatusCode::SERVICE_UNAVAILABLE {
            cancellation.cancel();
        }

        let router = Router::new().route(SLOW_PATH, get(std::future::pending::<StatusCode>));
        let service = apply_http_middleware(router, metrics, http_config, cancellation);
        let request = Request::get(SLOW_PATH).body(Body::empty()).expect(REQUEST_ERROR);

        let response = service.oneshot(request).await.expect(RESPONSE_ERROR);

        assert_eq!(response.status(), expected_status);
        assert!(response.headers().contains_key(REQUEST_ID_HEADER));

        let mut encoded = Vec::new();
        TextEncoder::new().encode(&registry.gather(), &mut encoded).expect(ENCODE_METRICS_ERROR);
        let metrics_text = String::from_utf8(encoded).expect(METRICS_TEXT_ERROR);

        assert!(metrics_text.contains(&format!(
            "orders_http_requests_total{{method=\"GET\",route=\"/slow\",status=\"{}\"}} 1",
            expected_status.as_u16()
        )));

        let logs = String::from_utf8(log_output.0.lock().expect(LOCK_LOGS_ERROR).clone()).expect(LOG_TEXT_ERROR);
        let status_label = format!("status={}", expected_status.as_u16());

        assert_eq!(
            logs.lines().filter(|line| line.contains(REQUEST_LOG_MESSAGE) && line.contains(&status_label)).count(),
            1,
            "{logs}"
        );
    }
}
