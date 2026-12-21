# service-telemetry

A single crate for service observability. Logs and traces are always available. Cargo features enable the remaining components.

| Feature | Adds |
|---|---|
| `metrics` | prometheus metrics |
| `axum` | HTTP server layers and Kubernetes samples |
| `tonic` | layers of gRPC server |

If you only need one part, you can take a separate `telemetry-*` crate.

## 1. Copy the folders.

You need all the folders below, even if part of the features is off: Cargo reads their manifests. The parts that are off are not compiled.

```bash
mkdir -p crates
cp -R ../rust_crates/crates/service-telemetry crates/
cp -R ../rust_crates/crates/telemetry-tracing crates/
cp -R ../rust_crates/crates/telemetry-metrics crates/
cp -R ../rust_crates/crates/telemetry-axum crates/
cp -R ../rust_crates/crates/telemetry-tonic crates/
cp -R ../rust_crates/crates/tokio-async-context crates/
cp -R ../rust_crates/crates/tokio-async-context-macros crates/
```

## 2. Connect to Cargo.toml

```toml
[dependencies]
service-telemetry = { path = "crates/service-telemetry", features = ["axum", "metrics"] }
```

If the project is not described as workspace, add the `[workspace]` block with the `members = [".", "crates/*"]` string to the beginning of `Cargo.toml`.

## 3. Add settings.

```yaml
telemetry:
  service:
    environment: local
    version: 0.1.0
  logging:
    level: info
    format: json             # json (by default) or text
  otel:
    enabled: true
    endpoint: http://localhost:4317
    sample_ratio: 1.0
  metrics:                   # I need feature metrics.
    metric_prefix: orders
```

## 4. Use it in code.

```rust
use service_telemetry::metrics::prometheus::Registry;
use service_telemetry::{TelemetryConfig, metrics, observability};

async fn run_with_telemetry(telemetry_config: &TelemetryConfig) -> anyhow::Result<()> {
    let tracer_provider = telemetry_config.init_tracing("orders-service")?;

    let registry = Registry::new();
    metrics::register_standard_metrics(&registry, &telemetry_config.metrics, &telemetry_config.service.version)?;

    // Does the address /metrics give metrics::encode_metrics(&registry)?

    observability::shutdown_telemetry(tracer_provider);

    Ok(())
}
```

How to connect HTTP layers and gRPC layers is written in `crates/telemetry-axum/README.md` and `crates/telemetry-tonic/README.md`. The difference is one: imports begin with `service_telemetry::`, such as `service_telemetry::http_layers::...` and `service_telemetry::grpc_interceptors::...`. The full example of the service is in `documentation/getting_started.md`.

## 5. Check.

Logs appear in the console, and the `/metrics` address gives the string `orders_build_info{version="0.1.0"} 1`.

## If something doesn't work.

| A message. | Reason. |
|---|---|
| `failed to read .../crates/telemetry-tonic/Cargo.toml` | not all folders from step 1 are copied |
| `unresolved import service_telemetry::http_layers` | not included feature `axum` |
| `no field metrics on type TelemetryConfig` | not included feature `metrics` |
