# Run with Docker Compose

For the full [Postman walkthrough](../postman/README.md), run `make docker-up-search` and select **Orders — Docker** on port 18080.

Run `make docker-compose up` for all dependencies, including search and observability. This stops the Docker copy of Orders. Start `orders_service` from your [IDE](run_local.md) on port 8080 with the default configuration. Stop the IDE process before `make docker-compose down`. Both commands preserve volumes.

The base environment includes a PostgreSQL primary and replica, one PgBouncer instance, Kafka, and catalog and billing stubs. `make local-up` runs the Rust service on the host. `make docker-up` runs one application instance in Docker. Both use the `rust_clean_orders` Compose project by default. For a fresh database, choose an unused [project name](../README.md#quick-start) before starting the stack.

```bash
make docker-up
make smoke PORT=18080
make docker-down
```

`make docker-up-search` adds Elasticsearch, Kibana and observability. `make smoke-search PORT=18080` runs a full refund, checks the billing result and searches for the order by its product name. Use `make local-up-search` to run the same profile with Rust on the host. Kafka is available in both profiles.

## Addresses and settings

For browser links and connections from the host, see [Infrastructure access](#infrastructure-access).

| Component | Address inside the Compose network |
| --- | --- |
| Orders | `app:8080` |
| PostgreSQL | `pg-node-1:5432` and `pg-node-2:5432` |
| PgBouncer | `pgbouncer:5432` |
| Kafka | `kafka:9092` |
| Catalog | `catalog-mock:8080` |
| Billing | `billing-mock:8080` |
| Elasticsearch | `elasticsearch:9200` |
| Grafana | `grafana:3000` |

Published ports bind to loopback. Change them using the `ORDERS_*_PORT` variables in the Compose files. When running Rust on the host with custom ports, update the corresponding `APP__…` connection settings. Orders uses the same PgBouncer address across failover. [Service configuration](../config/config.yaml) · [Database routing](postgres.md)

`make docker-down` preserves PostgreSQL, the billing stub's SQLite data, Kafka logs and Elasticsearch documents. Reuse the same project name to resume indexing retained events after switching from the base stack to the search profile. The new Kafka volume starts empty when upgrading from a broker that stored events only in the container. The writer selection is stored alongside the project configuration. The catalog and billing stubs use the same image and run in separate modes. [Stub image](../deploy/mocks/Dockerfile)

## Infrastructure access

<details>
<summary>Ports, dashboards and Kafka commands for Compose and Minikube</summary>

- **Docker Compose.** Run `make docker-up` for the base stack or `make docker-up-search` to include search and observability. Compose publishes the ports below on loopback. If you override a port with an `ORDERS_*_PORT` variable, update the corresponding Orders connection setting for host runs.
- **Minikube.** Run `make k8s-up` for Orders and observability, or `make k8s-up SEARCH=true` to also start Elasticsearch and Kibana. In a separate terminal, run `make k8s-forward` and leave it running while you use the local addresses below. Press Ctrl+C to stop forwarding. Stop Compose with `make docker-down` before forwarding the shared ports.

| Component | Docker Compose | Minikube |
| --- | --- | --- |
| Swagger UI | [Open](http://127.0.0.1:18080/swagger-ui) | [Open](http://127.0.0.1:18080/swagger-ui) |
| Orders OpenAPI JSON | [Spec](http://127.0.0.1:18080/api-docs/openapi.json) | [Spec](http://127.0.0.1:18080/api-docs/openapi.json) |
| Orders probes and metrics | [Live](http://127.0.0.1:18080/live), [ready](http://127.0.0.1:18080/ready), [metrics](http://127.0.0.1:18080/metrics) | Same ports and paths |
| Catalog and Billing stub health | [Catalog `/health`](http://127.0.0.1:18090/health) · [Billing `/health`](http://127.0.0.1:18091/health) | [Catalog `/health`](http://127.0.0.1:18090/health) · [Billing `/health`](http://127.0.0.1:18091/health) |
| PostgreSQL | Node 1 at `127.0.0.1:15432`, node 2 at `127.0.0.1:15433` | Current primary at `127.0.0.1:15432` |
| PgBouncer | `127.0.0.1:16432` | `127.0.0.1:16432` |
| Kafka | `localhost:19092` from the host | `kafka:9092` inside the cluster. See the command below. |
| Elasticsearch HTTP API | [127.0.0.1:19200](http://127.0.0.1:19200/) with `make docker-up-search` | [127.0.0.1:19200](http://127.0.0.1:19200/) with `SEARCH=true` |
| Kibana | [127.0.0.1:15601](http://127.0.0.1:15601/) with `make docker-up-search` | [127.0.0.1:15601](http://127.0.0.1:15601/) with `SEARCH=true` |
| Grafana | [127.0.0.1:13000](http://127.0.0.1:13000/) with `make docker-up-search` | [127.0.0.1:13000](http://127.0.0.1:13000/) |
| Prometheus | [UI](http://127.0.0.1:19090/) · [Scrape targets](http://127.0.0.1:19090/targets) with `make docker-up-search` | [UI](http://127.0.0.1:19090/) · [Scrape targets](http://127.0.0.1:19090/targets) |
| Jaeger | [127.0.0.1:16687](http://127.0.0.1:16687/) with `make docker-up-search` | [127.0.0.1:16687](http://127.0.0.1:16687/) |
| Alloy | [127.0.0.1:12345](http://127.0.0.1:12345/) with `make docker-up-search` | [127.0.0.1:12345](http://127.0.0.1:12345/) |
| cAdvisor | [127.0.0.1:18081](http://127.0.0.1:18081/) with `make docker-up-search` | Kubelet metrics under the `cadvisor` job in [Prometheus targets](http://127.0.0.1:19090/targets) |
| Tempo HTTP API | `http://127.0.0.1:13200` with `make docker-up-search` | `http://127.0.0.1:13200` |
| Loki HTTP API | `http://127.0.0.1:13100` with `make docker-up-search` | `http://127.0.0.1:13100` |
| OpenTelemetry Collector | gRPC at `127.0.0.1:14317`, HTTP traces at `http://127.0.0.1:14318/v1/traces` with `make docker-up-search` | gRPC at `127.0.0.1:14317`, HTTP traces at `http://127.0.0.1:14318/v1/traces` |

Use the `postgres` and `pgbouncer` jobs on the [Prometheus targets page](http://127.0.0.1:19090/targets) to check the internal exporters. In Grafana, use **Explore** with Tempo for traces or Loki for logs. [Database connection examples](postgres.md#exercise-failover-in-docker-compose) · [Observability guide](observability.md)

To list Kafka topics in Minikube, run the broker's CLI inside the cluster. If you set `K8S_PROFILE` or `K8S_NS`, substitute those values for the context and namespace below.

```bash
kubectl --context orders -n orders exec statefulset/kafka -- \
  /opt/kafka/bin/kafka-topics.sh --bootstrap-server kafka:9092 --list
```

</details>
