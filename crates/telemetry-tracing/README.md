# telemetry-tracing

Logs (JSON or plain text) and sending tracks over OTLP. If you need more metrics and HTTP layers, it is more convenient to take `service-telemetry`.

## 1. Copy the file.

```bash
mkdir -p crates
cp -R ../rust_crates/crates/telemetry-tracing crates/
```

You don't need other folders.

## 2. Connect to Cargo.toml

```toml
[dependencies]
telemetry-tracing = { path = "crates/telemetry-tracing" }
tracing = "0.1.44"
```

If the project is not described as workspace, add the `[workspace]` block with the `members = [".", "crates/*"]` string to the beginning of `Cargo.toml`.

## 3. Add settings.

```yaml
service:
  environment: local     # falls into the trappings of Traces
  version: 0.1.0
  availability_zone: dc1 # optional: cloud.availability_zone attribute
logging:
  level: info,h2=warn    # what kind of messages to write
  format: json           # json (by default) or text
  # non_blocking: true # write from a separate stream; when buffer overflows, lines are lost.
  # thread_fields: true # name and thread id in each line
  # source_location: true # file and source line number in each row
otel:
  enabled: true          # false - Logic only
  endpoint: http://localhost:4317
  sample_ratio: 1.0      # the share of tracks that are sent: from 0.0 to 1.0
```

## 4. Use it in code.

Call initialization with the first line of `main`, and when you exit, send the remaining traces:

```rust
use telemetry_tracing::observability::{init_telemetry, shutdown_telemetry};
use telemetry_tracing::{LoggingConfig, OtelConfig, ServiceConfig};

async fn run_with_telemetry(otel_config: &OtelConfig, logging_config: &LoggingConfig, service_config: &ServiceConfig) -> anyhow::Result<()> {
    let tracer_provider = init_telemetry(otel_config, logging_config, service_config, "orders-service")?;

    tracing::info!("service started");

    shutdown_telemetry(tracer_provider);

    Ok(())
}
```

You can initialize only once after running the program, a repeated call will return the error.

If `non_blocking` is enabled in the settings, call `init_telemetry_with_guard`: it returns `TelemetryGuard`, and when you exit, you need to call it `shutdown()` to add a log buffer. Conventional `init_telemetry` with this setting will return the error.

## 5. Check.

A JSON string with an `"message":"service started"` field will appear in the console. Traces are visible in Jaeger or Tempo if the `deploy/observability` stack is running.

## If something doesn't work.

| A message. | Reason. |
|---|---|
| `parse logging.level` | error in the line `level` |
| `install tracing subscriber` | initialization caused a second time |
| `logging.non_blocking requires init_telemetry_with_guard` | `non_blocking: true` only works with `init_telemetry_with_guard`. |
| no trails. | not running an otel-collector or an incorrect `endpoint`; `sample_ratio: 0` disables sending |
