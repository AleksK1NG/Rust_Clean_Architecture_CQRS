//! GRPC server metrics.

use prometheus::{HistogramOpts, HistogramVec, IntCounterVec, IntGauge, IntGaugeVec, Opts, Registry};
use tonic::Code;

/// Buckets of gRPC latency, seconds: from 1 ms to 10 seconds.
const GRPC_DURATION_BUCKETS: &[f64] = &[0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];

/// Generic metrics of the gRPC server; tags are the full method path (`/orders.v1.OrderService/GetOrder`) and gRPC code.
pub struct GrpcMetrics {
    requests_total: IntCounterVec,
    request_duration_seconds: HistogramVec,
    requests_in_flight: IntGaugeVec,
    active_streams: IntGaugeVec,
}

impl GrpcMetrics {
    /// Registers `{metric_prefix}_grpc_*` metrics in `metrics_registry`.
    ///
    /// # Errors
    ///
    /// The incorrect name of a metric or metric with such a name has already been registered.
    pub fn new(metrics_registry: &Registry, metric_prefix: &str) -> prometheus::Result<Self> {
        let requests_total = IntCounterVec::new(
            Opts::new(
                format!("{metric_prefix}_grpc_requests_total"),
                "Total number of gRPC requests by method and status code.",
            ),
            &["method", "code"],
        )?;
        let request_duration_seconds = HistogramVec::new(
            HistogramOpts::new(
                format!("{metric_prefix}_grpc_request_duration_seconds"),
                "gRPC request duration until response headers by method and status code.",
            )
            .buckets(GRPC_DURATION_BUCKETS.to_vec()),
            &["method", "code"],
        )?;
        let requests_in_flight = IntGaugeVec::new(
            Opts::new(
                format!("{metric_prefix}_grpc_requests_in_flight"),
                "Number of gRPC requests waiting for response headers.",
            ),
            &["method"],
        )?;
        let active_streams = IntGaugeVec::new(
            Opts::new(format!("{metric_prefix}_grpc_active_streams"), "Number of currently open streaming RPCs."),
            &["method"],
        )?;

        metrics_registry.register(Box::new(requests_total.clone()))?;
        metrics_registry.register(Box::new(request_duration_seconds.clone()))?;
        metrics_registry.register(Box::new(requests_in_flight.clone()))?;
        metrics_registry.register(Box::new(active_streams.clone()))?;

        Ok(Self {
            requests_total,
            request_duration_seconds,
            requests_in_flight,
            active_streams,
        })
    }

    /// Takes into account the completed request.
    pub fn observe_request(&self, grpc_method: &str, grpc_status_code: Code, duration_seconds: f64) {
        let grpc_status_code = code_label(grpc_status_code);
        self.requests_total.with_label_values(&[grpc_method, grpc_status_code]).inc();
        self.request_duration_seconds
            .with_label_values(&[grpc_method, grpc_status_code])
            .observe(duration_seconds);
    }

    /// It takes into account the request in processing while the returned guard is alive.
    pub fn track_in_flight_request(&self, grpc_method: &str) -> InFlightRequestGuard {
        let requests_in_flight = self.requests_in_flight.with_label_values(&[grpc_method]);
        requests_in_flight.inc();

        InFlightRequestGuard { requests_in_flight }
    }

    /// Remove the in-flight series of methods that are not in the server.
    pub fn forget_in_flight_method(&self, grpc_method: &str) {
        // The series may no longer exist: it was deleted by a parallel request for the same path.
        let _ = self.requests_in_flight.remove_label_values(&[grpc_method]);
    }

    /// Takes into account the open stream as long as the returned guard lives.
    pub fn track_active_stream(&self, grpc_method: &str) -> ActiveStreamGuard {
        let active_streams = self.active_streams.with_label_values(&[grpc_method]);
        active_streams.inc();

        ActiveStreamGuard { active_streams }
    }
}

/// Open stream; closes at drop.
pub struct ActiveStreamGuard {
    active_streams: IntGauge,
}

impl Drop for ActiveStreamGuard {
    fn drop(&mut self) {
        self.active_streams.dec();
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

/// Stable low-cardinality gRPC tag.
fn code_label(grpc_status_code: Code) -> &'static str {
    match grpc_status_code {
        Code::Ok => "OK",
        Code::Cancelled => "CANCELLED",
        Code::Unknown => "UNKNOWN",
        Code::InvalidArgument => "INVALID_ARGUMENT",
        Code::DeadlineExceeded => "DEADLINE_EXCEEDED",
        Code::NotFound => "NOT_FOUND",
        Code::AlreadyExists => "ALREADY_EXISTS",
        Code::PermissionDenied => "PERMISSION_DENIED",
        Code::ResourceExhausted => "RESOURCE_EXHAUSTED",
        Code::FailedPrecondition => "FAILED_PRECONDITION",
        Code::Aborted => "ABORTED",
        Code::OutOfRange => "OUT_OF_RANGE",
        Code::Unimplemented => "UNIMPLEMENTED",
        Code::Internal => "INTERNAL",
        Code::Unavailable => "UNAVAILABLE",
        Code::DataLoss => "DATA_LOSS",
        Code::Unauthenticated => "UNAUTHENTICATED",
    }
}
