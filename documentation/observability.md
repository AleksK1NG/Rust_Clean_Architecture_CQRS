# Observability

Docker Compose and minikube use the same observability stack. Shared configuration lives in `deploy/observability/`. The Orders Helm chart links to those files and keeps Kubernetes-specific configuration in `deploy/helm/orders/files/k8s/`.

## Signal flow

- **Traces.** Orders sends OTLP gRPC to the OpenTelemetry Collector, which forwards traces to Jaeger and Tempo. Set `otel.endpoint` to `http://localhost:14317` when running Rust on the host. Compose and minikube use `http://otel-collector:4317`.
- **Metrics.** Prometheus scrapes Orders, the PostgreSQL and PgBouncer exporters, and cAdvisor. On minikube, container metrics come from kubelet's cAdvisor endpoint. For `cargo run` or an IDE launch, Prometheus scrapes `host.docker.internal:8080`.
- **Logs.** Orders writes JSON to stdout when `logging.format` is `json`. Alloy reads container or pod logs and ships them to Loki. `level` is a label, while `trace_id` and `request_id` come from the `http_request` span and are stored as structured metadata. Compose passes `COMPOSE_PROJECT_NAME` to Alloy so it collects logs only from that project. Host process logs stay in the terminal.
- **Dashboards.** Grafana queries Prometheus, Tempo and Loki. Jaeger also offers a trace UI.

## Access the stack

See [Infrastructure access](docker_compose.md#infrastructure-access) for startup commands, browser links, API addresses and OTLP ports for Docker Compose and Minikube.

## Service metrics

The registry is initialized during application bootstrap and exposed at `GET /metrics` on port 8080. [Application bootstrap](../src/app/mod.rs)

| Metric | Type | Labels | Source |
| --- | --- | --- | --- |
| `orders_http_requests_total` | Counter | `method`, `route`, `status` | HTTP middleware |
| `orders_http_request_duration_seconds` | Histogram | `method`, `route` | HTTP middleware |
| `orders_http_requests_in_flight` | Gauge | — | HTTP middleware |
| `orders_billing_reconciliation_total` | Counter | `outcome` | Billing worker, including unknown outcomes |
| `orders_build_info` | Gauge | `version` | Build metadata |
| `orders_db_pool_connections`, `orders_db_pool_available_connections`, `orders_db_pool_waiting`, `orders_db_pool_max_connections` | Gauge | `pool` | Pool snapshot at scrape time. The label is the configured endpoint name. |
| `tokio_*` | Gauge and counter | `worker` for `tokio_worker_*` | Runtime worker count, live tasks, queue depth, busy seconds, parks and wakeups |
| `process_*` | Gauge and counter | — | CPU, RSS, threads and file descriptors through the Linux process collector |

Prometheus labels the Orders targets with `job="orders"` and `instance`. Use the PostgreSQL role and replication metrics to follow a failover, and the PgBouncer and Orders pool metrics to inspect connection availability. [Database failover](postgres.md)

## Outbox backlog

When a committed order is missing from search, check the outbox on the PostgreSQL writer. This read-only query runs on demand.

```sql
SELECT count(*) AS pending_events,
       extract(epoch FROM now() - min(created_at)) AS oldest_pending_seconds
FROM outbox_events
WHERE processed_at IS NULL;
```

An empty queue returns zero events and a null age. The count includes batches waiting for Kafka acknowledgements or a database commit. Run the query again after a few polling intervals. If the oldest age keeps increasing, look for repeated event IDs in `outbox event publish failed` logs and check the broker error. A permanent rejection can keep the same batch pending, even when Kafka accepted some of its records.

The [relay](../src/outbox/relay.rs) retries the batch after rollback. Correct the cause of the rejection and check that the backlog drains. Manually marking a failed event processed can leave search missing that order revision. If the queue is empty, check the consumer, retry and dead-letter topics and Elasticsearch refresh.

## Dashboards

Open Grafana's **Orders** folder. Prometheus-backed panels use the data source UID `prometheus`.

| Dashboard | Environment | Coverage |
| --- | --- | --- |
| **[Orders Overview](http://127.0.0.1:13000/d/orders-overview/orders-overview)** | Compose | Select app:8080 and your project for peak rates, CPU relative to quota, process and container memory, HTTP latency, response codes and the main pool. [One-minute k6 run](../benchmark/README.md) |
| **Orders HTTP** | Compose and minikube | Request rate, 5xx share, latency percentiles and heatmap, in-flight requests, selected database endpoint and pool metrics |
| **Orders Runtime** | Compose and minikube | Process and Tokio runtime metrics, pools, and CPU, memory, throttling, disk and network metrics for containers or pods |
| **Postgres** | Compose | Node roles, availability, replica lag, replication slots and retained WAL, database size, connections, transactions, rows, cache hits, long transactions, deadlocks, conflicts and temporary files |
| **PgBouncer** | Compose and minikube | Active and waiting clients, server connections, maximum wait, request and transaction rates, latency and traffic |
| **CloudNativePG** | Minikube | Operator and instance metrics. Panels that depend on kube-state-metrics need that component. |

In Compose, select your project in **Orders Runtime** before choosing a container. Some containers have no disk I/O series in cAdvisor. Select **All** to see data from services such as PostgreSQL.

Shared dashboard JSON lives in `deploy/observability/grafana/dashboards/`. Kubernetes-specific dashboards live in `deploy/helm/orders/files/k8s/dashboards/`. To keep a UI edit, export the dashboard as JSON and update the corresponding file.

## Correlate logs, traces and metrics

- **Log to trace.** In Grafana Explore, query Loki with `{service="app"}` in Compose or `{service="orders"}` in minikube. Use the record's `trace_id` to open the trace in Tempo or Jaeger.
- **Trace to log.** Open a trace in Tempo and select **Logs for this span**. Filter Loki with `{service=~"app.*"} | trace_id="…"` if needed.
- **Trace to metrics.** Open **Related metrics** for the `http_request` span to see request rates by status and p99 latency for its `http.route`.
- **Request ID to log.** Take `x-request-id` from the HTTP response and query `{service="app"} | json | request_id="<id>"`.

Process panels require Linux. Host logs run outside Alloy's collection path. The demo retains Prometheus data for seven days, Loki logs for 72 hours and Tempo traces for 336 hours. Jaeger stores traces in memory until restart. Minikube network panels can be empty if kubelet's cAdvisor cannot see pod network interfaces in the Docker runtime.

## Deadlines and worker failures

The access logger and request metrics wrap deadline handling. For monitored routes, a deadline contributes one HTTP 504 and a cancelled request contributes one HTTP 503. The request ID remains available in the response.

An unexpected worker exit or panic triggers readiness removal and graceful shutdown. Look for the worker error followed by `service failed`. Normal termination signals use the same drain sequence and exit successfully. The process flushes telemetry after logging the final result.
