//! HTTP server metrics.

use prometheus::{HistogramOpts, HistogramVec, IntCounterVec, IntGauge, Opts, Registry};

/// HTTP latency bundles, seconds: from 1 ms to 10 s.
const HTTP_DURATION_BUCKETS: &[f64] = &[0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];

/// Generic HTTP server metrics; `matched_route` is a route pattern (`/v1/users/{id}`), not a specific path.
pub struct HttpMetrics {
    requests_total: IntCounterVec,
    request_duration_seconds: HistogramVec,
    requests_in_flight: IntGauge,
}

impl HttpMetrics {
    /// Registers `{metric_prefix}_http_*` metrics in `metrics_registry`.
    ///
    /// # Errors
    ///
    /// The incorrect name of a metric or metric with such a name has already been registered.
    pub fn new(metrics_registry: &Registry, metric_prefix: &str) -> prometheus::Result<Self> {
        let requests_total = IntCounterVec::new(
            Opts::new(
                format!("{metric_prefix}_http_requests_total"),
                "Total number of HTTP requests by method, route and status.",
            ),
            &["method", "route", "status"],
        )?;
        let request_duration_seconds = HistogramVec::new(
            HistogramOpts::new(
                format!("{metric_prefix}_http_request_duration_seconds"),
                "HTTP request duration by method and route.",
            )
            .buckets(HTTP_DURATION_BUCKETS.to_vec()),
            &["method", "route"],
        )?;
        let requests_in_flight = IntGauge::new(format!("{metric_prefix}_http_requests_in_flight"), "Number of HTTP requests being processed.")?;

        metrics_registry.register(Box::new(requests_total.clone()))?;
        metrics_registry.register(Box::new(request_duration_seconds.clone()))?;
        metrics_registry.register(Box::new(requests_in_flight.clone()))?;

        Ok(Self {
            requests_total,
            request_duration_seconds,
            requests_in_flight,
        })
    }

    /// Takes into account the completed request.
    pub fn observe_request(&self, http_method: &str, matched_route: &str, http_status: u16, duration_seconds: f64) {
        self.requests_total
            .with_label_values(&[http_method, matched_route, &http_status.to_string()])
            .inc();
        self.request_duration_seconds
            .with_label_values(&[http_method, matched_route])
            .observe(duration_seconds);
    }

    /// It takes into account the request in processing while the returned guard is alive.
    pub fn track_in_flight_request(&self) -> InFlightRequestGuard {
        self.requests_in_flight.inc();

        InFlightRequestGuard {
            requests_in_flight: self.requests_in_flight.clone(),
        }
    }
}

/// Request in processing; removed at drop, including when the client has left and the future is dashed.
pub struct InFlightRequestGuard {
    requests_in_flight: IntGauge,
}

impl Drop for InFlightRequestGuard {
    fn drop(&mut self) {
        self.requests_in_flight.dec();
    }
}
