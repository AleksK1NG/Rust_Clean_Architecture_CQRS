//! Interceptor Prometheus-metric gRPC (tower Layer): counter by method and code, duration, requests in processing.

use std::{
    sync::Arc,
    task::{Context, Poll},
};

use tokio::time::Instant;
use tonic::Code;
use tower::{Layer, Service};

use crate::{
    grpc_interceptors::{
        constants::UNKNOWN_METHOD,
        utils::{BoxFuture, grpc_status::parse_grpc_code},
    },
    grpc_metrics::GrpcMetrics,
};

/// Creates [`MetricsService`]; is placed by an external interceptor to see `AsyncContextInterceptor` responses (deadline, cancel).
#[derive(Clone)]
pub struct MetricsInterceptor {
    grpc_metrics: Arc<GrpcMetrics>,
    bypass_methods: &'static [&'static str],
}

impl MetricsInterceptor {
    /// Layer writing in `grpc_metrics`; paths from `bypass_methods` (`/pkg.Service/Method`) go past metrics.
    pub fn new(grpc_metrics: Arc<GrpcMetrics>, bypass_methods: &'static [&'static str]) -> Self {
        Self { grpc_metrics, bypass_methods }
    }
}

impl<S> Layer<S> for MetricsInterceptor {
    type Service = MetricsService<S>;

    fn layer(&self, inner_service: S) -> Self::Service {
        MetricsService {
            inner: inner_service,
            grpc_metrics: Arc::clone(&self.grpc_metrics),
            bypass_methods: self.bypass_methods,
        }
    }
}

/// It counts queries by method and code, the duration is up to the answer headers.
///
/// The code is taken from `grpc-status` in the headlines; if it is not, the answer is successful (`OK`).
/// in the trailers, it doesn't fit here.
#[derive(Clone)]
pub struct MetricsService<S> {
    inner: S,
    grpc_metrics: Arc<GrpcMetrics>,
    bypass_methods: &'static [&'static str],
}

impl<S, ReqBody, ResBody> Service<http::Request<ReqBody>> for MetricsService<S>
where
    S: Service<http::Request<ReqBody>, Response = http::Response<ResBody>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    ReqBody: Send + 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = BoxFuture<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, task_context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(task_context)
    }

    fn call(&mut self, grpc_request: http::Request<ReqBody>) -> Self::Future {
        // Ready to call the service take yourself, in its place – a clone (see the documentation tower:::Service).
        let service_clone = self.inner.clone();
        let mut inner_service = std::mem::replace(&mut self.inner, service_clone);

        if self.bypass_methods.contains(&grpc_request.uri().path()) {
            return Box::pin(inner_service.call(grpc_request));
        }

        let grpc_method = grpc_request.uri().path().to_owned();
        let grpc_metrics = Arc::clone(&self.grpc_metrics);
        let started_at = Instant::now();

        Box::pin(async move {
            let in_flight_request = grpc_metrics.track_in_flight_request(&grpc_method);

            let grpc_response = inner_service.call(grpc_request).await?;

            drop(in_flight_request);

            let grpc_status_code = parse_grpc_code(grpc_response.headers());
            if grpc_status_code == Code::Unimplemented {
                // The path is unknown to the server: remove its in-flight series so that the client does not inflate cardinality.
                grpc_metrics.forget_in_flight_method(&grpc_method);
                grpc_metrics.observe_request(UNKNOWN_METHOD, grpc_status_code, started_at.elapsed().as_secs_f64());
            } else {
                grpc_metrics.observe_request(&grpc_method, grpc_status_code, started_at.elapsed().as_secs_f64());
            }

            Ok(grpc_response)
        })
    }
}
