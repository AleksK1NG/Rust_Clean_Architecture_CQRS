use std::convert::Infallible;
use std::time::Duration;

use http::{Request, Response};
use telemetry_tonic::grpc_interceptors::async_context_interceptor::AsyncContextInterceptor;
use tokio_async_context::{AsyncContext, cancellation, deadline, get, request_id, try_current};
use tonic::{Code, Status, body::Body};
use tower::{Layer, ServiceExt, service_fn};
use uuid::Uuid;

struct Tenant(String);

#[tokio::test(start_paused = true)]
async fn interceptor_propagates_request_context_and_limits_unary_deadlines() {
    let context_layer = AsyncContextInterceptor::new(Duration::from_secs(1), Duration::from_millis(200), &["/test/Stream"], &["/test/Bypass"])
        .with_context_enricher(|request_headers, async_context| async_context.with(Tenant(request_headers["x-tenant"].to_str().unwrap().to_owned())));

    let grpc_service = context_layer.layer(service_fn(|grpc_request: Request<()>| async move {
        if grpc_request.uri().path() == "/test/Bypass" {
            assert!(try_current().is_err());
            assert!(grpc_request.extensions().get::<AsyncContext>().is_none());
        } else {
            let async_context = grpc_request.extensions().get::<AsyncContext>().unwrap();
            assert_eq!(async_context.request_id(), request_id());
            assert_eq!(get::<Tenant>().unwrap().0, "acme");
        }

        match grpc_request.uri().path() {
            "/test/Slow" => tokio::time::sleep(Duration::from_secs(10)).await,
            "/test/Cancel" => {
                cancellation().cancel();
                std::future::pending::<()>().await;
            }
            "/test/Stream" => {
                assert!(deadline().is_none());
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            _ => {}
        }

        Ok::<_, Infallible>(Response::new(Body::empty()))
    }));

    let request_id = Uuid::new_v4().to_string();

    for (path, expected_code, expected_elapsed) in [
        ("/test/Slow", Some(Code::DeadlineExceeded), Duration::from_millis(200)),
        ("/test/Cancel", Some(Code::Cancelled), Duration::ZERO),
        ("/test/Stream", None, Duration::from_secs(1)),
        ("/test/Bypass", None, Duration::ZERO),
    ] {
        let started_at = tokio::time::Instant::now();
        let grpc_response = grpc_service
            .clone()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .header("x-request-id", &request_id)
                    .header("x-tenant", "acme")
                    .header("grpc-timeout", "5S")
                    .body(())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(started_at.elapsed(), expected_elapsed);
        assert_eq!(Status::from_header_map(grpc_response.headers()).map(|status| status.code()), expected_code);
        assert_eq!(
            grpc_response.headers().get("x-request-id").map(|header_value| header_value.to_str().unwrap()),
            (path != "/test/Bypass").then_some(request_id.as_str())
        );
    }
}

#[cfg(feature = "metrics")]
#[tokio::test]
async fn metrics_interceptor_buckets_unknown_methods_and_skips_bypassed_paths() {
    use std::sync::Arc;

    use prometheus::Registry;
    use telemetry_tonic::grpc_interceptors::metrics_interceptor::MetricsInterceptor;
    use telemetry_tonic::grpc_metrics::GrpcMetrics;

    let metrics_registry = Registry::new();
    let grpc_metrics = Arc::new(GrpcMetrics::new(&metrics_registry, "test").unwrap());

    let grpc_service = MetricsInterceptor::new(grpc_metrics, &["/test/Bypass"]).layer(service_fn(|grpc_request: Request<()>| async move {
        let grpc_response = match grpc_request.uri().path() {
            "/test/Missing" => Status::unimplemented("unknown").into_http(),
            _ => Response::new(Body::empty()),
        };
        Ok::<_, Infallible>(grpc_response)
    }));

    for path in ["/test/Present", "/test/Missing", "/test/Bypass"] {
        grpc_service.clone().oneshot(Request::builder().uri(path).body(()).unwrap()).await.unwrap();
    }

    let metric_families = metrics_registry.gather();
    let request_metrics = metric_families
        .iter()
        .find(|metric_family| metric_family.name() == "test_grpc_requests_total")
        .unwrap();
    assert_eq!(request_metrics.get_metric().len(), 2);
    assert!(request_metrics.get_metric().iter().all(|metric| metric.get_counter().get_value() == 1.0));

    let grpc_methods = request_metrics
        .get_metric()
        .iter()
        .flat_map(|metric| metric.get_label())
        .filter(|metric_label| metric_label.name() == "method")
        .map(|metric_label| metric_label.value())
        .collect::<Vec<_>>();
    assert!(grpc_methods.contains(&"/test/Present"));
    assert!(grpc_methods.contains(&"unknown"));
    assert!(!grpc_methods.contains(&"/test/Missing"));
    assert!(!grpc_methods.contains(&"/test/Bypass"));
}
