# Test Orders

Run the [Postman collection](../postman/README.md) to check checkout, refunds, search and expected errors against a running demo.

| Command | Coverage |
| --- | --- |
| `make lint` | [Rustfmt and Clippy](rust-lint-format.md) with all targets and features |
| `make test` | Fast workspace tests and doctests |
| `make test-integration` | PostgreSQL, Kafka and Elasticsearch integration tests through Testcontainers |
| `make test-all` | Fast and integration tests |
| `make smoke` | HTTP order creation, duplicate payment rejection, confirmation, payment and completion |
| `make smoke-search PORT=18080` | Full refund, lost provider responses and Elasticsearch search |
| `make k8s-smoke SEARCH=true` | The same extended scenario through Kubernetes port forwarding |

Integration tests start isolated containers on dynamic ports. Install Docker and `curl`. The first run may pull container images.

- Order tests cover independent creations, conflicting commands, order versions and recovery after lost payment or refund responses. [Order flow](../tests/container/orders_flow.rs)
- [HTTP tests](../tests/container/orders_flow/http.rs) send requests through the Axum router. They check private delivery fields, billing links, validation errors and both search pagination modes.
- [Publisher tests](../tests/container/outbox_publisher.rs) verify keys, headers and payloads against Kafka and exercise a broker rejection. The [relay tests](../tests/container/outbox_relay.rs) use a controlled publisher and real PostgreSQL to check rollback and retry.
- Projection tests cover retries, two paths to the dead-letter queue and handling of older events. [Order projection](../tests/container/orders_projection.rs)
- Lifecycle tests launch the service binary, check probes and metrics, and send SIGTERM. [Service lifecycle](../tests/container/service_lifecycle.rs)
- Database tests cover read-only endpoints, local statement timeouts, rollback and COPY. [Database pool](../tests/container/db_pool.rs)

For coverage reports, install `cargo-llvm-cov`, `llvm-tools-preview` and Python 3.9+. Run `make coverage` to generate the report and `make coverage-open` to view it.

## Transaction checks

Run only the order flow, [outbox storage](../tests/container/outbox_pg_repository.rs) and [relay](../tests/container/outbox_relay.rs) tests against disposable PostgreSQL containers.

```sh
cargo test --locked -p orders_service --features container-tests --test container -- \
  orders_flow:: outbox_pg_repository:: outbox_relay:: --test-threads=3
```

The tests compare PostgreSQL `xmin` values across related rows before any worker changes them. They also force failures after earlier writes, test conflicting transitions, exercise stale Billing claims, check that empty polls reuse a session and coordinate two workers to verify `SKIP LOCKED`. For one test, replace the three filters with its full name and add `--exact`.

[Reproduce each scenario](transactions.md#local-checks) lists the expected database state, separate opt-in pg-pool tests, and an isolated Compose setup for the two HTTP flows. The [library examples](../crates/pg-pool/docs/microservice.md) exercise commit and rollback using temporary tables on a direct connection.

## Billing stub scenarios

The stub approves operations by default. To set the outcome for the next payment on an order, send the following request after confirming the order and before paying:

```bash
curl -fsS -X PUT "http://127.0.0.1:18091/scenarios/$ORDER_ID/payment" \
  -H 'Content-Type: application/json' -d '{"status":"declined"}'
```

The scenario `{"status":"succeeded","disconnect":true}` records the successful operation and closes the initial connection before sending a response. The next GET to the billing stub returns the saved result. Use `refund` as the last URL segment to configure a refund.
