# Transactions in Orders

[Architecture](clean_architecture.md) · [Six ways to use pg-pool](../crates/pg-pool/docs/microservice.md) · [Local checks](#local-checks)

Confirming an order changes its status and creates an `order.confirmed` event. If only the status reached PostgreSQL, the search index would miss that revision. A refund needs a third write. Without a Billing operation, the order could remain in `refund_pending` indefinitely.

The application commits all the writes for one transition together. [Order](../src/orders/domain/order.rs) decides whether the transition is valid. [Repository SQL](../src/orders/repository/postgres/queries.rs) locks and persists the rows. PostgreSQL makes the local changes atomic. Kafka delivery and the provider's final answer happen later.

## From a borrowed transaction to a task-local context

Earlier versions borrowed a connection and passed a transaction reference to each repository. This excerpt shows the previous creation flow.

```rust
let mut conn = self.db_pool.get_conn().await.map_err(OrdersError::internal)?;

let tx = self.db_pool.begin(&mut conn).await.map_err(OrdersError::internal)?;

self.orders_repository.insert_order(&tx, &order, &create_order_command.delivery).await?;

let event = OrderOutboxEvent::created(&order)?;

self.outbox_repository.create_outbox_event(&tx, &event).await.map_err(OrdersError::internal)?;

tx.commit().await.map_err(OrdersError::internal)?;
```

A `&DbTransaction` parameter required a transaction for a locking read. A method accepting `&dyn DbExecutor` could also take a plain connection by mistake. Both signatures exposed a PostgreSQL dependency in the port.

Today [CreateOrderCommandHandler::handle](../src/orders/usecase/commands/create_order.rs) uses `#[transaction_context]`. It validates the command, calls Catalog and builds the aggregate before the following steps.

```rust
let tx = self.db_pool.start_transaction().await?;

self.orders_repository.insert_order(&order, &create_order_command.delivery).await?;

self.outbox_repository.create_outbox_event(&OrderOutboxEvent::created(&order)?).await?;

tx.commit().await?;

Ok(order)
```

The handler still chooses when the transaction begins and ends. The adapter now enforces the transaction requirement. Using a different pool fails before SQL reaches the server. See the [Orders tests](../tests/container/orders_flow.rs) and [Outbox tests](../tests/container/outbox_pg_repository.rs).

### What the attribute does

[Cargo.toml](../Cargo.toml) enables `macros` and `transaction-context`. The [transaction_context macro](../crates/pg-pool-macros/src/lib.rs) preserves the async function signature and wraps its body. Consider this example.

```rust
#[pg_pool::transaction_context]
async fn check_scope(pool: &pg_pool::DbPool) -> Result<(), pg_pool::DbError> {
    let tx = pool.start_transaction().await?;

    tx.rollback().await
}
```

The expansion is equivalent to the following code.

```rust
async fn check_scope(pool: &pg_pool::DbPool) -> Result<(), pg_pool::DbError> {
    pg_pool::context::scope(async move {
        let tx = pool.start_transaction().await?;

        tx.rollback().await
    })
    .await
}
```

Entering `scope` leaves the connection in the pool and the completion decision with the caller. Billing sometimes needs to commit a provider response before reporting a revision mismatch. Rolling back on every `Err` would lose that response.

### Connection lifetime

In [context.rs](../crates/pg-pool/src/context.rs), `CURRENT` is available while Tokio polls the scoped future. Moving between worker threads preserves the session. A nested scope reuses the outer scope.

| Step | Context state | PostgreSQL session |
| --- | --- | --- |
| Enter the handler | `Idle` | No checkout yet |
| `start_transaction()` | `Changing` reserves the slot before the first await | Check out a connection, run `BEGIN READ WRITE` and apply local settings |
| Execute statements | `Active` holds the session and pool identity | Sequential queries share one connection and retain row locks |
| `commit()` or `rollback()` | `Changing` until completion, then `Idle` | Return the connection to the pool after acknowledgment |
| Exit with unfinished work | Dropping `ContextTransaction` frees the slot | Discard and close the connection. PostgreSQL rolls back an open transaction when the session ends |

Calling `start_transaction()` again while the slot is occupied returns `TransactionAlreadyActive`. Calling it outside a scope returns `TransactionContextMissing`. Once the first transaction finishes, the same scope can start another. An executor from the previous transaction returns `TransactionClosed` if reused.

[HTTP middleware](../src/infra/middleware.rs) manages the request ID, trace metadata, deadline and cancellation. Catalog can take time, workers run independently of HTTP, and ordinary queries can execute individual statements. Each command or worker operation therefore installs its own transaction scope. The HTTP deadline and PostgreSQL `statement_timeout` apply independently.

## How a repository chooses a connection

[Infrastructure::initialize and OrderServices::new](../src/app/dependencies.rs) create the pool and pass clones to command handlers and adapters. [App::run](../src/app/mod.rs) shares that `Arc<DbPool>` with Outbox and the relay. Two independently created pools retain separate identities even with identical settings. Using the wrong pool in an active transaction produces `TransactionPoolMismatch`.

[OrdersRepository](../src/orders/ports/orders_repository.rs), [BillingRepository](../src/orders/ports/billing_repository.rs) and [OutboxRepository](../src/outbox/repository_traits.rs) take only operation arguments. The [PostgreSQL adapter](../src/orders/repository/postgres/orders_repository.rs) chooses the executor.

```rust
async fn get_order_by_id(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError> {
    query_order_by_id(self.db_pool.executor(), GET_ORDER_BY_ID_SQL, order_id).await
}

async fn get_order_by_id_for_update(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError> {
    query_order_by_id(self.db_pool.transaction_executor()?, GET_ORDER_BY_ID_FOR_UPDATE_SQL, order_id).await
}
```

| Operation | Executor | Without an active transaction |
| --- | --- | --- |
| Read an order, delivery details, orders list, Billing status or successful payment ID | `executor()` | One checkout per statement |
| Lock, create or update an order | `transaction_executor()?` | `TransactionRequired` before SQL |
| Create, claim, reschedule, pause or finish a [Billing operation](../src/orders/repository/postgres/billing_repository.rs) | `transaction_executor()?` | `TransactionRequired` |
| Insert, lock, mark or delete an [outbox event](../src/outbox/repository/outbox_pg_repository.rs) | `transaction_executor()?` | `TransactionRequired` |

Both executors use the current session inside a transaction. Reading an order after claiming a payment therefore participates in the claim transaction. [DbExecutorExt](../crates/pg-pool/src/query.rs) prepares SQL using the connection's statement cache and binds parameters. [Row mappers](../src/orders/repository/postgres/mappers.rs) validate the restored values and domain invariants.

In **autocommit**, PostgreSQL gives each standalone statement its own transaction. [GetOrderQueryHandler](../src/orders/usecase/queries/get_order.rs) reads the order and delivery details sequentially. The two queries can use different connections and see different snapshots. Orders records delivery details at creation. The [order list](../src/orders/usecase/queries/list_customer_orders.rs) and [operation status](../src/orders/usecase/queries/get_billing_operation.rs) each need one query. All three handlers only need their repository port.

## Five commands

For an existing order the handler starts a transaction, reads the order with `FOR UPDATE`, calls the aggregate and saves the changes with an [outbox snapshot](../src/orders/usecase/events/order_outbox_event.rs). Recipient details stay in a separate table and never enter the event.

| Handler | Checks and writes | Result after commit |
| --- | --- | --- |
| [Create](../src/orders/usecase/commands/create_order.rs) | Validate products, limits and delivery, fetch prices and build the order with a new UUID v7 before checkout. Insert the order, delivery details and `order.created`. | `created`, revision 1, HTTP 201 |
| [Confirm](../src/orders/usecase/commands/confirm_order.rs) | Require `created`. Update the order and record `order.confirmed`. | `confirmed`, revision 2, HTTP 200 |
| [Pay](../src/orders/usecase/commands/pay_order.rs) | Require `confirmed`. Insert a pending payment for the new revision, update the order and add `order.payment_requested`. | `payment_pending`, HTTP 202 and a `Location` for polling |
| [Cancel](../src/orders/usecase/commands/cancel_order.rs) | For `created` or `confirmed`, record `order.cancelled`. For `paid`, record `order.refund_requested`, find the successful payment ID and insert a full refund request. | `cancelled` and HTTP 200, or `refund_pending` and HTTP 202 |
| [Complete](../src/orders/usecase/commands/complete_order.rs) | Require `paid`. Update the order and record `order.completed`. | `completed`, HTTP 200 |

[Transition rules](../src/orders/domain/order_status.rs) apply to the locked row. If two clients confirm revision 1, the second waits. After the first commit it reads revision 2 and receives `409`. If the first transaction rolls back, the second can succeed. When payment races cancellation, only one transition wins. Cancellation leaves no payment request. An order in `payment_pending` has one request and cannot be canceled.

### Billing between transactions

[BillingWorker::run](../src/orders/worker/billing_worker.rs) calls [reconcile_next_pending_billing_operation](../src/orders/usecase/billing/reconcile_billing_operation.rs). Each attempt has one scope. The `operation_id` stays the same across calls for that payment. Each claim receives a new `lock_id`.

1. **Claim the operation.** An `UPDATE` using `FOR UPDATE SKIP LOCKED` selects a due row and sets `lock_id` and `locked_until`. An empty queue triggers rollback and returns `Idle`. Before commit the reconciler checks the state, revision, amount, currency and operation kind.
2. **Handle invalid records.** For an invalid Billing revision, a corrupt order or mismatched details, set `next_check_at = 'infinity'`, clear the claim and commit the pause before returning an error for manual reconciliation. A transient SQL read error rolls back the claim. Other operations remain available.
3. **Contact Billing.** Committing the claim frees the connection. The client calls `GET /operations/{id}` and sends `PUT` with that same ID only if the operation is absent. After a lost reply the next attempt can retrieve the stored result.
4. **Reschedule if needed.** For an unknown outcome or `pending`, a new transaction updates `next_check_at` and releases the claim only if the owner still matches. Losing the claim triggers rollback and returns `Superseded`.
5. **Settle a final result.** A new transaction locks the order and updates the pending operation by ID and `lock_id`. If another worker has taken over, the transaction rolls back. A matching revision allows the result, order and event to commit together. When the domain rejects a known outcome, the reconciler commits just that outcome, logs the identifiers and returns an error. Applying it to a different revision could overwrite a later decision.

Payment success moves the order to `paid`. A decline restores `confirmed`. Refund success moves it to `cancelled` and a decline restores `paid`. A new payment attempt after a decline gets a new operation. Recovery after a lost reply continues the original one.

### Outbox and redelivery

[OutboxRelay::publish_batch](../src/outbox/relay.rs) opens one transaction per batch. The [query](../src/outbox/repository/queries.rs) uses `FOR UPDATE SKIP LOCKED` to skip rows held by other workers. An empty batch rolls back and releases its connection.

The relay keeps the locks while [KafkaOutboxPublisher](../src/outbox/publisher/kafka_outbox_publisher.rs) waits for acknowledgments. It then marks the published IDs and commits. On publication failure or timeout, it rolls back. Some messages may already have reached Kafka. If the commit acknowledgment is lost, the markers may also have persisted. The next poll selects only rows that still look unprocessed.

The [consumer](../src/orders/api/kafka/order_event.rs) validates the key and snapshot. The [Elasticsearch adapter](../src/orders/repository/elasticsearch/orders_repository.rs) uses external document versions so an older event cannot overwrite a newer order. Delivery can repeat.

`delete_processed_events` calculates a retention cutoff once. Each `delete_processed_batch` opens a fresh scope and transaction, deletes old processed rows and commits. An empty batch rolls back. Stopping between batches preserves earlier commits.

## Errors, cancellation and concurrency

- A missing order or rejected transition triggers an explicit rollback. The [HTTP adapter](../src/orders/api/http/errors.rs) returns `404` or `409` respectively. Invalid input, an unavailable product and a Catalog failure produce `400`, `422` and `503`.
- [OrdersError](../src/orders/usecase/errors.rs) preserves the underlying `DbError` or `OutboxError`. Clients receive a generic `500`. A failed or interrupted query marks the transaction for rollback through `QueryLease`. Commit then returns `RollbackRequired`.
- Dropping a command future before commit discards the unfinished session. After COMMIT is sent, a broken connection can cause `CommitOutcomeUnknown`. A dropped future has no caller to receive that error. An HTTP timeout alone cannot establish rollback. Check the order and operation IDs before retrying. Each new creation generates another order ID.
- `tokio::spawn` starts a task without its parent's PostgreSQL context. Its fresh `executor()` uses autocommit. A child that needs a transaction must install a separate scope and commit independently.
- `join!` and `try_join!` poll branches in the current task. Overlapping statements in one active scope can return `TransactionBusy`. `try_join!` can cancel other branches at the first error. Orders runs these statements sequentially. Two attributed commands can run under `join!` outside a shared scope. The [Outbox test](../tests/container/outbox_pg_repository.rs) uses a separate task to hold a row until the second worker signals.

<a id="local-checks"></a>

## Check the behavior locally

### Targeted PostgreSQL tests

Run from the project root with Docker available. Testcontainers creates isolated databases on dynamic ports. Tests inject failures only in those databases.

```sh
cargo test --locked -p orders_service --features container-tests --test container -- \
  orders_flow:: outbox_pg_repository:: outbox_relay:: --test-threads=3
```

To reject the refund insert after changing the order and writing the event, select this single test by its full name.

```sh
cargo test --locked -p orders_service --features container-tests --test container -- \
  --exact orders_flow::failed_refund_insert_rolls_back_order_and_outbox
```

Use the following name fragments as filters without `--exact`.

| Filter | Expected result |
| --- | --- |
| `installing_a_context` | Pool availability changes only when the transaction starts. |
| `conflicting_catalog_prices` | Validation and Catalog errors surface even with a closed pool. No orders or events remain. |
| `creation_and_payment_each_commit` | Creation rows share one `xmin`, and payment rows share another. Compare before later updates. |
| `order_locks_and_writes`, `outbox_requires_a_transaction` | Missing transactions fail. A duplicate insert prevents commit and discards even the first write. |
| `event_without_commit`, `failed_outbox_insert` | Exiting without commit leaves no event. A rejected creation event also rolls back the order and delivery. |
| `failed_refund_insert` | The order remains `paid` at revision 4 with one operation and four events. |
| `concurrent_commands_apply_once` | One confirmation and payment, recovery of lost payment and refund replies, and ordinary reads without a transaction scope. |
| `concurrent_payment_and_cancellation` | Only the winning revision 3 and its event persist. |
| `stale_worker_cannot_reschedule` | A former owner cannot reschedule or settle a reclaimed operation. |
| `invalid_order_is_paused`, `invalid_billing_revision`, `inconsistent_payment_amount` | Invalid records pause before any provider call. A transient SQL error allows a new claim. |
| `stale_revision_preserves` | The provider response persists. The newer order remains unchanged and receives no event. |
| `concurrent_workers_skip_locked` | The second worker sees only the second row until the first worker rolls back. |
| `relay_retries_failed_publication` | Failure leaves `processed_at` empty. Retry succeeds. Cleanup deletes only expired processed rows. |
| `empty_billing_polls`, `empty_publish_and_cleanup` | Empty polls reuse the PostgreSQL session. |

### Two HTTP flows in an isolated Compose project

Use Rust, Docker Compose with `!override` support, Bash, `curl`, `jq` and `uuidgen`. Run all commands in one terminal at the repository root. Check that the ports are free and that no `APP__*` variables redirect Orders to other services. This setup uses its own state directory, volumes and one PostgreSQL node.

```bash
work=$(mktemp -d)
project="orders_tx_$(uuidgen | tr '[:upper:]' '[:lower:]')"
mkdir "$work/pg-state"

cat > "$work/ports.env" <<EOF
ORDERS_PG_STATE_DIR=$work/pg-state
ORDERS_PG_NODE_1_PORT=25432
ORDERS_PGBOUNCER_PORT=26432
ORDERS_KAFKA_PORT=29092
ORDERS_ELASTICSEARCH_PORT=29200
EOF

cat > "$work/override.yml" <<'EOF'
services:
  catalog-mock:
    image: ${COMPOSE_PROJECT_NAME}-mocks
    ports: !override ["127.0.0.1:28090:8080"]
    environment:
      CATALOG_PUBLIC_URL: http://127.0.0.1:28090
  billing-mock:
    image: ${COMPOSE_PROJECT_NAME}-mocks
    ports: !override ["127.0.0.1:28091:8080"]
EOF

orders_tx_compose() {
    docker compose -p "$project" --env-file "$work/ports.env" \
      -f docker-compose.yml -f "$work/override.yml" --profile search "$@"
}

orders_tx_compose build catalog-mock
orders_tx_compose up --no-build -d --wait pg-node-1 pgbouncer catalog-mock billing-mock kafka elasticsearch
```

Connect the examples and [library tests](../crates/pg-pool/tests/transaction_models.rs) directly to this disposable database. The cancellation test creates and drops its own table. The filters cover repeated starts, different pools, expired executors, isolated scopes, spawned tasks, cancellation and rejection of commit after an interrupted query.

```sh
PGHOST=127.0.0.1 PGPORT=25432 PGUSER=orders PGPASSWORD=orders PGDATABASE=orders \
  cargo test --locked -p pg-pool --features macros,transaction-context \
  --test transaction_models -- --ignored autocommit_and_manual_guards \
  cancelling_a_task concurrent_scopes aborted_query
```

Connect Orders to [PgBouncer](../deploy/pgbouncer/pgbouncer.ini). The `orders` route uses transaction pooling and `orders_migrations` uses session pooling. The temporary configuration disables trace export to the main environment.

```bash
sed -e 's/127.0.0.1:8080/127.0.0.1:28080/' \
    -e 's/port: 16432/port: 26432/g' \
    -e 's/:19092/:29092/g' -e 's/:19200/:29200/g' \
    -e 's/:18090/:28090/g' -e 's/:18091/:28091/g' \
    -e '/^otel:$/,/^outbox:$/s/enabled: true/enabled: false/' \
    config/config.yaml > "$work/config.yaml"

cargo build --locked -p orders_service
target/debug/orders_service --config "$work/config.yaml" > "$work/orders.log" 2>&1 &
orders_pid=$!

BILLING_MOCK_URL=http://127.0.0.1:28091 SMOKE_SEARCH=true SMOKE_DISCONNECT=true \
  bash deploy/scripts/smoke.sh 28080
```

The [script](../deploy/scripts/smoke.sh) waits for readiness and prints two order IDs. The `confirm`, `pay`, `complete` and `cancel` requests have empty bodies.

1. The first flow confirms an order, requests payment and repeats the request. The duplicate returns `409`. After payment, completion leaves the order at `completed` revision 5, with one successful payment and five events.
2. The second flow sends `PUT /scenarios/{order_id}/{kind}` with `{"disconnect":true}` before payment and refund. [Local Billing](../deploy/mocks/mock.py) stores each operation in SQLite and closes the connection. Look for `billing outcome unknown` followed by `billing operation settled` for each ID. Expect `cancelled` revision 6, one payment, one refund referencing its `payment_id` and six events. The script searches by product and status.

Check storage and delivery independently. If the relay has yet to mark the last batch, wait for the next poll.

```bash
orders_tx_compose exec -T pg-node-1 psql -U orders -d orders -v ON_ERROR_STOP=1 <<'SQL'
SELECT version, success FROM _sqlx_migrations;
SELECT id, status, version, total FROM orders ORDER BY id;
SELECT order_id, id, kind, status, payment_id, amount, lock_id FROM billing_operations ORDER BY id;
SELECT id, aggregate_id, event_type, payload->>'version', processed_at IS NOT NULL FROM outbox_events ORDER BY id;
SQL

orders_tx_compose exec -T pgbouncer env PGPASSWORD=orders \
  psql -h 127.0.0.1 -U orders -d pgbouncer -c 'SHOW POOLS'

orders_tx_compose exec -T billing-mock python -c \
  "import sqlite3; print(sqlite3.connect('file:/data/billing.sqlite?mode=ro', uri=True).execute('SELECT * FROM operations').fetchall())"

orders_tx_compose exec -T kafka /opt/kafka/bin/kafka-console-consumer.sh \
  --bootstrap-server localhost:9092 --topic orders.events.v1 --from-beginning \
  --max-messages 11 --timeout-ms 10000 --formatter-property print.key=true \
  --formatter-property print.headers=true

orders_tx_compose exec -T kafka /opt/kafka/bin/kafka-consumer-groups.sh \
  --bootstrap-server localhost:9092 --describe --group orders-service-search-indexer

curl -fsS http://127.0.0.1:29200/orders-v1/_search |
  jq '.hits.hits[] | {id: ._id, version: ._source.version, status: ._source.status}'
```

A fresh database should contain three successful migrations, two orders, three operations without active claims and 11 processed events. Compare IDs, amounts and operation kinds with SQLite. Match Kafka `event_id` and `event_type` to Outbox, the key to `aggregate_id` and the message to `payload`. Check that the consumer has caught up. Compare each document's ID, status and revision with `orders`.

Stop only the process and temporary project started above. Save the log first if you need it for troubleshooting.

```bash
kill -TERM "$orders_pid"
wait "$orders_pid"

orders_tx_compose down --volumes
docker image rm "${project}-mocks"
rm "$work/config.yaml" "$work/orders.log" "$work/ports.env" "$work/override.yml"
rmdir "$work/pg-state" "$work"
```
