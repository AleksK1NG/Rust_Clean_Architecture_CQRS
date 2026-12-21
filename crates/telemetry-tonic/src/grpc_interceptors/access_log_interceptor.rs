//! Access log gRPC (tower Layer): The query string is the method, response code, response time, and metadata of the query.

use std::task::{Context, Poll};

use tokio::time::Instant;
use tower::{Layer, Service};

use crate::{
    grpc_interceptors::utils::{BoxFuture, grpc_status::parse_grpc_code, metadata_format::format_metadata},
    request_headers::{REQUEST_ID_HEADER, parse_header},
};

/// Creates [`AccessLogService`]; is placed by the most external interceptor to see all answers, including deadline and cancellation.
#[derive(Debug, Clone, Copy)]
pub struct AccessLogInterceptor {
    bypass_methods: &'static [&'static str],
}

impl AccessLogInterceptor {
    /// The paths from `bypass_methods` (`/pkg.Service/Method`) go past the access log.
    pub fn new(bypass_methods: &'static [&'static str]) -> Self {
        Self { bypass_methods }
    }
}

impl<S> Layer<S> for AccessLogInterceptor {
    type Service = AccessLogService<S>;

    fn layer(&self, inner_service: S) -> Self::Service {
        AccessLogService {
            inner: inner_service,
            bypass_methods: self.bypass_methods,
        }
    }
}

/// Writes `info` for each query: method, code, duration before the answer headers, `request_id` and metadata of the query.
///
/// The code is taken from `grpc-status` in the headlines; the error that streams later in the trailers does not get there.
/// `request_id` is from the `x-request-id` response (sets `AsyncContextInterceptor`). Sensitive metadata is hidden.
#[derive(Debug, Clone)]
pub struct AccessLogService<S> {
    inner: S,
    bypass_methods: &'static [&'static str],
}

impl<S, ReqBody, ResBody> Service<http::Request<ReqBody>> for AccessLogService<S>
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
        let metadata = format_metadata(grpc_request.headers());

        let started_at = Instant::now();

        Box::pin(async move {
            let grpc_response = inner_service.call(grpc_request).await?;

            tracing::info!(
                grpc.method = %grpc_method,
                grpc.code = ?parse_grpc_code(grpc_response.headers()),
                request_id = parse_header(grpc_response.headers(), REQUEST_ID_HEADER),
                duration_ms = started_at.elapsed().as_secs_f64() * 1000.0,
                metadata = %metadata,
                "grpc access",
            );

            Ok(grpc_response)
        })
    }
}
