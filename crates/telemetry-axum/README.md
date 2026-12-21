# telemetry-axum

Layers for the HTTP server on axum: span for each request, time-limited query context, query log, metrics. Here are the Kubernetes sample flags.

## 1. Copy the folders.

```bash
mkdir -p crates
cp -R ../rust_crates/crates/telemetry-axum crates/
cp -R ../rust_crates/crates/tokio-async-context crates/
cp -R ../rust_crates/crates/tokio-async-context-macros crates/
```

## 2. Connect to Cargo.toml

```toml
[dependencies]
telemetry-axum = { path = "crates/telemetry-axum", features = ["metrics"] }
axum = "0.8.9"
```

Feature `metrics` adds `prometheus_middleware` and `HttpMetrics`. Without it, the layers work, but there's no metric.

If the project is not described as workspace, add the `[workspace]` block with the `members = [".", "crates/*"]` string to the beginning of `Cargo.toml`.

## 3. Settings

There's no separate config. Demand time and prefix metrics are transmitted in the code.

## 4. Use it in code.

Order is important: the last `.layer()` is triggered first.

```rust
use std::sync::Arc;
use std::time::Duration;

use axum::routing::get;
use axum::{Router, middleware};
use telemetry_axum::http_layers::async_context_middleware::async_context_middleware;
use telemetry_axum::http_layers::async_context_settings::AsyncContextSettings;
use telemetry_axum::http_layers::prometheus_middleware::prometheus_middleware;
use telemetry_axum::http_layers::request_logger_middleware::request_logger_middleware;
use telemetry_axum::http_layers::tracing_middleware::tracing_middleware;
use telemetry_axum::http_metrics::HttpMetrics;

async fn get_order_by_id() -> &'static str {
    "order"
}

fn build_router(http_metrics: Arc<HttpMetrics>) -> Router {
    Router::new()
        .route("/v1/orders/{id}", get(get_order_by_id))
        .route_layer(middleware::from_fn_with_state(AsyncContextSettings::new(Duration::from_secs(5)), async_context_middleware))
        .layer(middleware::from_fn(request_logger_middleware))
        .layer(middleware::from_fn_with_state(http_metrics, prometheus_middleware))
        .layer(middleware::from_fn(tracing_middleware))
}
```

Create metrics once: `HttpMetrics::new(&registry, "orders")` publishes `orders_http_*`. Here `registry` is `prometheus::Registry`.

### Meanings in the context of the request

The function receives headings and can put meaning into context:

```rust
use std::time::Duration;

use axum::http::HeaderMap;
use telemetry_axum::http_layers::async_context_settings::AsyncContextSettings;
use tokio_async_context::AsyncContext;

#[derive(Debug)]
struct TenantId(String);

fn add_tenant_to_context(request_headers: &HeaderMap, async_context: AsyncContext) -> AsyncContext {
    match request_headers.get("x-tenant-id").and_then(|header_value| header_value.to_str().ok()) {
        Some(tenant_id) => async_context.with(TenantId(tenant_id.to_owned())),
        None => async_context,
    }
}

fn build_context_settings() -> AsyncContextSettings {
    AsyncContextSettings::new(Duration::from_secs(5)).with_context_enricher(add_tenant_to_context)
}
```

For this example, add `tokio-async-context = { path = "crates/tokio-async-context" }`.

### Your fields in span request

The span fields are declared when you create them, so your field needs its own function: `http.response.status_code`, `trace_id` and `request_id` fields are mandatory.

```rust
use axum::extract::Request;
use axum::{Router, middleware};
use telemetry_axum::http_layers::tracing_middleware::{HttpSpanBuilder, tracing_middleware_with_span_builder};
use tracing::{Span, field::Empty};

fn build_order_request_span(http_request: &Request, matched_route: &str) -> Span {
    tracing::info_span!(
        "http_request",
        otel.name = format!("{} {matched_route}", http_request.method()),
        otel.kind = "server",
        http.response.status_code = Empty,
        trace_id = Empty,
        request_id = Empty,
        order_id = Empty,
    )
}

fn add_order_span_layer(http_router: Router) -> Router {
    http_router.layer(middleware::from_fn_with_state(
        build_order_request_span as HttpSpanBuilder,
        tracing_middleware_with_span_builder,
    ))
}
```

The handler fills in the field like this: `tracing::Span::current().record("order_id", 42);`. For this example, add `tracing = "0.1.44"`.

### Kubernetes sample

Create `KubernetesProbes::default()`, call `set_live(true)` and `set_ready(true)` at launch, and respond with 200 code to `/live` and `/ready` if `is_live()` and `is_ready()` return `true`. The full example is in `documentation/getting_started.md`.

## 5. Check.

Make a query. The answer should be `x-request-id` headers and, if tracks are enabled, `x-trace-id`. `http request` will appear in the logs.

## If something doesn't work.

| You can see. | Reason. |
|---|---|
| Label `route="unmatched"` | the request did not reach any route. |
| Response 504 `DEADLINE_EXCEEDED` | the request was not completed during `AsyncContextSettings`. |
| The span field is not filled | the field is not declared in the span construction function |
