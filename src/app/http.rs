//! Build an HTTP router: APIs, service endpoints, Swagger UI and the middleware stack.

use super::constants::UNKNOWN_PANIC;
use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use pg_pool::DbPool;
use service_telemetry::http_layers::tracing_middleware::tracing_middleware;
use service_telemetry::http_metrics::HttpMetrics;
use service_telemetry::probes::KubernetesProbes;
use tokio_util::sync::CancellationToken;
use tower::ServiceBuilder;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::timeout::TimeoutLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::config::HttpConfig;
use crate::infra::constants::{LIVE_PATH, METRICS_PATH, OPENAPI_JSON_PATH, READY_PATH, SWAGGER_UI_PATH};
use crate::infra::http_errors::{ApiError, error_envelope_middleware};
use crate::infra::metrics::{MetricsState, metrics_handler};
use crate::infra::middleware::{AsyncContextSettings, async_context_middleware, http_metrics_middleware, request_logger_middleware};
use crate::orders::api::http::{ORDERS_SEARCH_PAGE_PATH, ORDERS_SEARCH_PATH, OrdersApiDoc, orders_routes};
use crate::orders::usecase::SearchOrdersQueryHandler;

use crate::orders::api::http::OrderHandlers;

/// Keep a fixed upper bound even if a handler extends the task-local deadline.
const TIMEOUT_LAYER_MARGIN: Duration = Duration::from_secs(1);

/// The condition of the handlers `/live` and `/ready`.
#[derive(Clone)]
pub struct ProbesState {
    probes: Arc<KubernetesProbes>,
    db_pool: Arc<DbPool>,
    readiness_timeout: Duration,
}

impl ProbesState {
    /// Shares process and database state with the probe handlers.
    pub fn new(probes: Arc<KubernetesProbes>, db_pool: Arc<DbPool>, readiness_timeout: Duration) -> Self {
        Self {
            probes,
            db_pool,
            readiness_timeout,
        }
    }
}

/// Assemble the service endpoints and HTTP middleware.
///
/// Log and measure the final status even when the request deadline cancels the handler.
pub fn build_router(
    order_handlers: OrderHandlers,
    search_orders_query_handler: Option<Arc<SearchOrdersQueryHandler>>,
    probes_state: ProbesState,
    http_metrics: Arc<HttpMetrics>,
    metrics_state: MetricsState,
    http_config: HttpConfig,
    requests_cancellation_token: CancellationToken,
) -> Router {
    let service_routes = Router::new()
        .route(METRICS_PATH, get(metrics_handler).with_state(metrics_state))
        .route(LIVE_PATH, get(live_handler))
        .route(READY_PATH, get(ready_handler))
        .with_state(probes_state);

    let mut openapi_spec = OrdersApiDoc::openapi();
    if search_orders_query_handler.is_none() {
        openapi_spec.paths.paths.remove(ORDERS_SEARCH_PATH);
        openapi_spec.paths.paths.remove(ORDERS_SEARCH_PAGE_PATH);
    }

    let router = Router::new()
        .merge(orders_routes(order_handlers, search_orders_query_handler))
        .merge(service_routes)
        .merge(SwaggerUi::new(SWAGGER_UI_PATH).url(OPENAPI_JSON_PATH, openapi_spec));

    apply_http_middleware(router, http_metrics, http_config, requests_cancellation_token)
}

fn apply_http_middleware(router: Router, http_metrics: Arc<HttpMetrics>, http_config: HttpConfig, requests_cancellation_token: CancellationToken) -> Router {
    let request_timeout = http_config.request_timeout();
    let async_context_settings = AsyncContextSettings {
        request_timeout,
        requests_cancel: requests_cancellation_token,
    };

    let log_ignore_paths: Arc<[String]> = http_config.log_ignore_paths.into();

    router.layer(
        ServiceBuilder::new()
            .layer(middleware::from_fn(tracing_middleware))
            .layer(middleware::from_fn(error_envelope_middleware))
            .layer(middleware::from_fn_with_state(log_ignore_paths, request_logger_middleware))
            .layer(middleware::from_fn_with_state(http_metrics, http_metrics_middleware))
            .layer(middleware::from_fn_with_state(async_context_settings, async_context_middleware))
            .layer(CatchPanicLayer::custom(panic_response))
            .layer(TimeoutLayer::with_status_code(
                StatusCode::GATEWAY_TIMEOUT,
                request_timeout + TIMEOUT_LAYER_MARGIN,
            )),
    )
}

/// Liveness and startup report whether the process has started.
async fn live_handler(State(probes_state): State<ProbesState>) -> StatusCode {
    probe_status(probes_state.probes.is_live())
}

/// Readiness requires a running service and a writable database.
async fn ready_handler(State(probes_state): State<ProbesState>) -> StatusCode {
    if !probes_state.probes.is_ready() {
        return StatusCode::SERVICE_UNAVAILABLE;
    }

    match probes_state.db_pool.check_writable(probes_state.readiness_timeout).await {
        Ok(()) => probe_status(probes_state.probes.is_ready()),
        Err(error) => {
            tracing::debug!(%error, "database readiness check failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

/// 200 for a successful trial, 503 for an unsuccessful one.
fn probe_status(probe_succeeded: bool) -> StatusCode {
    if probe_succeeded { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }
}

/// Response to panic in the handler: ERROR log with panic message and 500 in JSON-envelope.
fn panic_response(panic_payload: Box<dyn Any + Send + 'static>) -> Response {
    let panic_message = panic_payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic_payload.downcast_ref::<&str>().copied())
        .unwrap_or(UNKNOWN_PANIC);

    tracing::error!(panic = panic_message, "http handler panicked");
    ApiError::internal().into_response()
}

#[cfg(test)]
#[path = "../../tests/unit/http_middleware.rs"]
mod tests;
