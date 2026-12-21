# telemetry-tonic

Layers for gRPC server on tonic: time-limited query context, query log, metrics.

## 1. Copy the folders.

```bash
mkdir -p crates
cp -R ../rust_crates/crates/telemetry-tonic crates/
cp -R ../rust_crates/crates/tokio-async-context crates/
cp -R ../rust_crates/crates/tokio-async-context-macros crates/
```

## 2. Connect to Cargo.toml

```toml
[dependencies]
telemetry-tonic = { path = "crates/telemetry-tonic", features = ["metrics"] }
tonic = "0.14.8"
tower = { version = "0.5", features = ["util"] }
```

Feature `metrics` adds `MetricsInterceptor` and `GrpcMetrics`.

If the project is not described as workspace, add the `[workspace]` block with the `members = [".", "crates/*"]` string to the beginning of `Cargo.toml`.

## 3. Settings

There's no separate config. Timeouts and method lists are transmitted in code.

## 4. Use it in code.

The layers are placed outside inwards in this order. The methods are given in the complete way:

```rust
use std::sync::Arc;
use std::time::Duration;

use telemetry_tonic::grpc_interceptors::access_log_interceptor::AccessLogInterceptor;
use telemetry_tonic::grpc_interceptors::async_context_interceptor::AsyncContextInterceptor;
use telemetry_tonic::grpc_interceptors::metrics_interceptor::MetricsInterceptor;
use telemetry_tonic::grpc_metrics::GrpcMetrics;
use tonic::transport::Server;
use tower::ServiceBuilder;

/// Streaming methods go without a deadline.
const STREAMING_METHODS: &[&str] = &["/orders.v1.OrderService/WatchOrders"];
/// Service methods go past the magazine and metrics.
const BYPASS_METHODS: &[&str] = &["/grpc.health.v1.Health/Watch"];

async fn serve_grpc(grpc_metrics: Arc<GrpcMetrics>) -> anyhow::Result<()> {
    let default_timeout = Duration::from_secs(5);
    let max_timeout = Duration::from_secs(30);

    let interceptors = ServiceBuilder::new()
        .layer(AccessLogInterceptor::new(BYPASS_METHODS))
        .layer(MetricsInterceptor::new(grpc_metrics, BYPASS_METHODS))
        .layer(AsyncContextInterceptor::new(default_timeout, max_timeout, STREAMING_METHODS, BYPASS_METHODS));

    // Instead of health_service, connect your .proto-generated service.
    let (_health_reporter, health_service) = tonic_health::server::health_reporter();

    Server::builder().layer(interceptors).add_service(health_service).serve("0.0.0.0:50051".parse()?).await?;

    Ok(())
}
```

Create metrics once: `GrpcMetrics::new(&registry, "orders")` publishes `orders_grpc_*`. Add `tonic-health = "0.14.8"` as an example.

The client can specify its response time with the `grpc-timeout` header, but it will not exceed `max_timeout`. Its values are added to the context of the request via ".with_context_enricher": the function receives the headers and `AsyncContext`.

## 5. Check.

Call any method. The `grpc access` string will appear in the logs, the `authorization` and `cookie` values are hidden in it, and a request without a response longer than a timeout will return `DEADLINE_EXCEEDED`.

## If something doesn't work.

| You can see. | Reason. |
|---|---|
| Label `method="unknown"` | caused by a non-existent method |
| Stream breaks off on timeout | the method is not specified in `STREAMING_METHODS` |
