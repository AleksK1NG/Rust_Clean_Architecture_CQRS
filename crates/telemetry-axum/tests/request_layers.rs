use std::future::pending;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::middleware;
use axum::routing::get;
use telemetry_axum::http_layers::async_context_middleware::async_context_middleware;
use telemetry_axum::http_layers::async_context_settings::AsyncContextSettings;
use tokio_async_context::{self as context, cancellation, request_id};
use tower::ServiceExt;
use uuid::Uuid;

struct Tenant(String);

#[tokio::test(start_paused = true)]
async fn middleware_propagates_request_id_and_enriched_context_and_enforces_deadline() {
    let middleware_settings = AsyncContextSettings::new(Duration::from_millis(100)).with_context_enricher(|request_headers, async_context| {
        let tenant_id = request_headers
            .get("x-tenant")
            .map(|header_value| header_value.to_str().unwrap())
            .unwrap_or_default();
        async_context.with(Tenant(tenant_id.to_owned()))
    });

    let http_router = Router::new()
        .route(
            "/context",
            get(|| async { format!("{}:{}", request_id(), context::get::<Tenant>().unwrap().0) }),
        )
        .route("/deadline", get(pending::<()>))
        .route(
            "/cancel",
            get(|| async {
                cancellation().cancel();
                pending::<()>().await;
            }),
        )
        .layer(middleware::from_fn_with_state(middleware_settings, async_context_middleware));

    let request_id = Uuid::new_v4().to_string();
    let http_response = http_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/context")
                .header("x-request-id", &request_id)
                .header("x-tenant", "acme")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(http_response.headers()["x-request-id"], request_id);
    assert_eq!(to_bytes(http_response.into_body(), 1024).await.unwrap(), format!("{request_id}:acme"));

    for (path, http_status, error_code) in [
        ("/deadline", StatusCode::GATEWAY_TIMEOUT, "DEADLINE_EXCEEDED"),
        ("/cancel", StatusCode::SERVICE_UNAVAILABLE, "REQUEST_CANCELLED"),
    ] {
        let http_response = http_router
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(http_response.status(), http_status);
        Uuid::parse_str(http_response.headers()["x-request-id"].to_str().unwrap()).unwrap();

        let response_body: serde_json::Value = serde_json::from_slice(&to_bytes(http_response.into_body(), 1024).await.unwrap()).unwrap();
        assert_eq!(response_body["error"]["code"], error_code);
    }
}

#[cfg(feature = "metrics")]
#[tokio::test]
async fn metrics_use_route_templates_and_release_the_in_flight_guard() {
    use std::sync::Arc;

    use prometheus::Registry;
    use telemetry_axum::http_layers::prometheus_middleware::prometheus_middleware;
    use telemetry_axum::http_metrics::HttpMetrics;

    let metrics_registry = Registry::new();
    let http_metrics = Arc::new(HttpMetrics::new(&metrics_registry, "test").unwrap());

    let http_router = Router::new()
        .route("/items/{id}", get(|| async { StatusCode::NO_CONTENT }))
        .layer(middleware::from_fn_with_state(http_metrics, prometheus_middleware));

    let http_response = http_router
        .oneshot(Request::builder().uri("/items/abc").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(http_response.status(), StatusCode::NO_CONTENT);

    let metric_families = metrics_registry.gather();
    let request_count_metric = &metric_families
        .iter()
        .find(|metric_family| metric_family.name() == "test_http_requests_total")
        .unwrap()
        .get_metric()[0];
    assert_eq!(request_count_metric.get_counter().get_value(), 1.0);
    assert!(
        request_count_metric
            .get_label()
            .iter()
            .any(|label| label.name() == "route" && label.value() == "/items/{id}")
    );
    assert!(
        request_count_metric
            .get_label()
            .iter()
            .any(|label| label.name() == "status" && label.value() == "204")
    );

    let in_flight_metric = &metric_families
        .iter()
        .find(|metric_family| metric_family.name() == "test_http_requests_in_flight")
        .unwrap()
        .get_metric()[0];
    assert_eq!(in_flight_metric.get_gauge().get_value(), 0.0);
}
