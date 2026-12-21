# telemetry-metrics

Prometheus metrics: build version, process, tokio runtime and text for the `/metrics` address. If you need more logs and HTTP layers, take `service-telemetry`.

## 1. Copy the file.

```bash
mkdir -p crates
cp -R ../rust_crates/crates/telemetry-metrics crates/
```

You don't need other folders.

## 2. Connect to Cargo.toml

```toml
[dependencies]
telemetry-metrics = { path = "crates/telemetry-metrics" }
```

If the project is not described as workspace, add the `[workspace]` block with the `members = [".", "crates/*"]` string to the beginning of `Cargo.toml`.

## 3. Add settings.

```yaml
metrics:
  metric_prefix: orders    # beginning of service metrics
  process_metrics: true    # optional; process only on Linux
  runtime_metrics: true    # optional; tokio runtime;
```

## 4. Use it in code.

`Registry` is a shared metric repository. Create it once. The call must go inside the running tokio runtime.

```rust
use telemetry_metrics::prometheus::{IntCounter, Registry};
use telemetry_metrics::{MetricsConfig, encode_metrics, register_metric, register_standard_metrics};

fn build_metrics_text(metrics_config: &MetricsConfig) -> anyhow::Result<String> {
    let metrics_registry = Registry::new();
    register_standard_metrics(&metrics_registry, metrics_config, "0.1.0")?;

    // Your service metric.
    let orders_created = register_metric(&metrics_registry, IntCounter::new("orders_created_total", "Created orders.")?)?;
    orders_created.inc();

    // Give this text to the address /metrics.
    encode_metrics(&metrics_registry)
}
```

## 5. Check.

In the text, the metric should be the line `orders_build_info{version="0.1.0"} 1`. `process_*` metrics are only available on Linux, on macOS they will not.

## If something doesn't work.

| A message. | Reason. |
|---|---|
| `tokio runtime metrics` | `register_standard_metrics` is called out of tokio runtime or disable `runtime_metrics` |
| duplicate metric error | the same metric is recorded twice in the same `Registry`. |
