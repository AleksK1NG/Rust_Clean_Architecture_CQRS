//! Interceptor of gRPC query context (tower Layer): `AsyncContext`, deadline, server span `grpc_request`.

use std::{
    task::{Context, Poll},
    time::Duration,
};

use http::{HeaderMap, HeaderValue};
use opentelemetry::{global, trace::TraceContextExt};
use tokio_async_context::{AsyncContext, StopReason};
use tonic::Status;
use tower::{Layer, Service};
use tracing::Instrument;
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::{
    grpc_interceptors::{
        constants::GRPC_TIMEOUT_HEADER,
        utils::{BoxFuture, grpc_timeout::parse_grpc_timeout},
    },
    request_headers::{HeaderExtractor, REQUEST_ID_HEADER, parse_header, parse_request_id},
};

/// Supplements the context of the query with metadata service values, such as reading consistency.
pub type GrpcContextEnricher = fn(&HeaderMap, AsyncContext) -> AsyncContext;

/// Creates [`AsyncContextService`].
#[derive(Debug, Clone, Copy)]
pub struct AsyncContextInterceptor {
    default_timeout: Duration,
    max_timeout: Duration,
    streaming_methods: &'static [&'static str],
    bypass_methods: &'static [&'static str],
    context_enricher: Option<GrpcContextEnricher>,
}

impl AsyncContextInterceptor {
    /// `default_timeout` - if the client did not send `grpc-timeout`; `max_timeout` is the upper limit of any deadline.
    /// `streaming_methods` - streaming methods (`/pkg.Service/Method`), their requests go without deadline;
    /// `bypass_methods` is the path that passes the interceptor: no context, span, and deadline.
    pub fn new(default_timeout: Duration, max_timeout: Duration, streaming_methods: &'static [&'static str], bypass_methods: &'static [&'static str]) -> Self {
        Self {
            default_timeout,
            max_timeout,
            streaming_methods,
            bypass_methods,
            context_enricher: None,
        }
    }

    /// Adds a function that complements the context of the request.
    pub fn with_context_enricher(mut self, context_enricher: GrpcContextEnricher) -> Self {
        self.context_enricher = Some(context_enricher);
        self
    }
}

impl<S> Layer<S> for AsyncContextInterceptor {
    type Service = AsyncContextService<S>;

    fn layer(&self, inner_service: S) -> Self::Service {
        AsyncContextService {
            inner: inner_service,
            settings: *self,
        }
    }
}

/// Executes a request inside `AsyncContext` and span `grpc_request`.
///
/// Deadline (`grpc-timeout` client or `default_timeout` client, no larger than `max_timeout`) is assigned only to unary requests.
/// the handler can replace it with a timeout method (`context::set_timeout`), streaming methods go without a deadline: their timeouts are in usecase.
/// Context cancellation is valid until the response headers are returned. Stop by deadline → `DEADLINE_EXCEEDED`, cancel → `CANCELLED`.
#[derive(Debug, Clone)]
pub struct AsyncContextService<S> {
    inner: S,
    settings: AsyncContextInterceptor,
}

impl<S, ReqBody> Service<http::Request<ReqBody>> for AsyncContextService<S>
where
    S: Service<http::Request<ReqBody>, Response = http::Response<tonic::body::Body>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    ReqBody: Send + 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = BoxFuture<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, task_context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(task_context)
    }

    fn call(&mut self, mut grpc_request: http::Request<ReqBody>) -> Self::Future {
        // Ready to call the service take yourself, in its place – a clone (see the documentation tower:::Service).
        let service_clone = self.inner.clone();
        let mut inner_service = std::mem::replace(&mut self.inner, service_clone);

        if self.settings.bypass_methods.contains(&grpc_request.uri().path()) {
            return Box::pin(inner_service.call(grpc_request));
        }

        let request_headers = grpc_request.headers();
        let request_id = parse_request_id(request_headers).unwrap_or_else(Uuid::new_v4);

        let is_streaming = self.settings.streaming_methods.contains(&grpc_request.uri().path());
        let request_timeout = parse_header(request_headers, GRPC_TIMEOUT_HEADER)
            .and_then(parse_grpc_timeout)
            .unwrap_or(self.settings.default_timeout)
            .min(self.settings.max_timeout);

        let request_span = tracing::info_span!(
            "grpc_request",
            grpc.method = grpc_request.uri().path(),
            request_id = %request_id,
            trace_id = tracing::field::Empty,
        );

        let parent_context = global::get_text_map_propagator(|propagator| propagator.extract(&HeaderExtractor(request_headers)));
        if let Err(parent_context_error) = request_span.set_parent(parent_context) {
            tracing::trace!(error = %parent_context_error, "set parent span from traceparent failed");
        }

        let mut async_context = AsyncContext::from_request_id(request_id);

        if !is_streaming {
            async_context = async_context.with_timeout(request_timeout);
        }

        let span_context = request_span.context().span().span_context().clone();
        if span_context.is_valid() {
            let trace_id = span_context.trace_id().to_string();
            request_span.record("trace_id", trace_id.as_str());
            async_context = async_context.with_trace_id(trace_id);
        }

        if let Some(context_enricher) = self.settings.context_enricher {
            async_context = context_enricher(request_headers, async_context);
        }

        grpc_request.extensions_mut().insert(async_context.clone());

        Box::pin(
            async move {
                // The answer is given or the client is gone → cancellation for anyone listening to the request token.
                let _cancel_on_drop = async_context.cancellation().drop_guard();

                let handle_request = inner_service.call(grpc_request);

                let mut grpc_response = match async_context.run_with_timeout(handle_request).await {
                    Ok(request_result) => request_result?,
                    Err(StopReason::DeadlineExceeded) => Status::deadline_exceeded("request deadline exceeded").into_http(),
                    Err(_) => Status::cancelled("request cancelled").into_http(),
                };

                if let Ok(request_id_header) = HeaderValue::try_from(request_id.to_string()) {
                    grpc_response.headers_mut().insert(REQUEST_ID_HEADER, request_id_header);
                }

                Ok(grpc_response)
            }
            .instrument(request_span),
        )
    }
}
