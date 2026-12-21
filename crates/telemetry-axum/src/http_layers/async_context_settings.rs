//! Settings [`crate::http_layers::async_context_middleware`].

use std::time::Duration;

use axum::http::HeaderMap;
use tokio_async_context::AsyncContext;

/// Complements the context of the query with the values of the header service, for example, the level of read consistency.
pub type HttpContextEnricher = fn(&HeaderMap, AsyncContext) -> AsyncContext;

/// Middleware state; connects via `axum::middleware::from_fn_with_state`.
#[derive(Debug, Clone, Copy)]
pub struct AsyncContextSettings {
    /// Deadline request; handler can replace it via `context::set_timeout`.
    pub request_timeout: Duration,
    /// It is not necessary to add context to the service.
    pub context_enricher: Option<HttpContextEnricher>,
}

impl AsyncContextSettings {
    /// Settings with a deadline request and without adding context.
    pub fn new(request_timeout: Duration) -> Self {
        Self {
            request_timeout,
            context_enricher: None,
        }
    }

    /// Adds a function that complements the context of the request.
    pub fn with_context_enricher(mut self, context_enricher: HttpContextEnricher) -> Self {
        self.context_enricher = Some(context_enricher);
        self
    }
}
