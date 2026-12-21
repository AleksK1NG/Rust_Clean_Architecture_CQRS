# Clean Architecture in the Orders service

## Where does the decision live?

A customer cancels an order. If payment has already succeeded, the service must refund it before reporting the order as cancelled. The distinction matters to the customer, the billing worker and the search index.

Read [Order::cancel](../src/orders/domain/order.rs) alongside [OrderStatus::cancel](../src/orders/domain/order_status.rs). The status determines whether the command is legal. The order applies the transition, increments its revision and records the update time. An invalid command or a version overflow leaves the previous state intact.

| Initial state | Domain outcome | State committed by the command | HTTP result |
| --- | --- | --- | --- |
| Created or confirmed | `Cancelled` | `cancelled` | 200 with the order |
| Paid | `RefundRequested` | `refund_pending` | 202 with a billing operation and a polling URL |
| Payment or refund pending, cancelled or completed | `InvalidTransition` | Unchanged | 409 |

Every successful creation receives a new UUID v7 from the service. Identical inputs can represent two purchases. A second confirmation of an already confirmed order fails without changing its revision or publishing another event.

## Follow one transaction

1. The [HTTP extractor](../src/orders/api/http/dto/requests.rs) requires an empty request body. The [handler](../src/orders/api/http/controller/commands.rs) wraps the path UUID in an `OrderId` and passes a `CancelOrderCommand`.
2. [CancelOrderCommandHandler::handle](../src/orders/usecase/commands/cancel_order.rs) opens a transaction and locks the order before checking its current state.
3. `order.cancel()` returns the event for the accepted transition. A refund requires the original successful payment ID. The [refund constructor](../src/orders/domain/billing_operation.rs) requires that ID and takes the amount and currency from the order.
4. The command stores the order revision, any refund operation and the [outbox snapshot](../src/orders/usecase/events/order_outbox_event.rs) using the same transaction. A failure before commit rolls back these writes together.
5. The adapter translates `CancelOrderResult` to an HTTP response. A client can poll the URL in `Location` to obtain the current billing status.

Command handlers and the billing reconciler call `update_order_status_by_id` and then `create_outbox_event` with the same transaction. Creation calls `insert_order` before recording the event.

The [storage traits](../src/orders/ports) and [outbox port](../src/outbox/repository_traits.rs) take domain arguments. The command owns the PostgreSQL boundary. `#[transaction_context]` installs an empty task-local scope. `start_transaction()` checks out a connection when the command needs it. Expected rejections explicitly roll back before the handler returns.

[Dependency injection](../src/app/dependencies.rs) shares one `Arc<DbPool>` with the PostgreSQL adapters. Ordinary reads use `executor()`, which joins the active transaction or runs one statement in autocommit. All writes and row locks require `transaction_executor()?`. A missing transaction fails before SQL. The HTTP middleware handles request metadata, deadlines and cancellation independently. See [transaction boundaries and failure cases](transactions.md) and the [pg-pool comparison](../crates/pg-pool/docs/microservice.md).

## Recover a missing provider reply

The [worker](../src/orders/worker/billing_worker.rs) calls [BillingReconciler::reconcile_next_pending_billing_operation](../src/orders/usecase/billing/reconcile_billing_operation.rs). A short transaction claims a pending operation. After releasing the connection the reconciler checks the provider and submits only when the operation is absent. Retries reuse the operation ID. This relies on the provider honoring that ID.

If the response is lost, the operation stays pending. A later pass checks the provider again. Both settlement and rescheduling check the lock ID in [SQL](../src/orders/repository/postgres/queries.rs). If another worker has reclaimed the operation, the stale worker reports `Superseded`. Successful refunds move the order to `cancelled`. A declined refund restores `paid`.

Before submission and settlement, the operation must match the order total and currency. A claim for an invalid order snapshot is paused with `next_check_at = infinity` and the lock released. Check the logged order and operation IDs against Billing before repairing the data and scheduling another check. Database query failures roll back the claim for retry.

Each new attempt records the pending order revision. Suppose payment at revision 3 was declined and a new attempt began at revision 5. Both revisions have the same pending status. The domain checks the operation’s order ID, revision and kind before submission and when applying the result. A stale claim is paused for manual reconciliation. If a final provider result arrives for a mismatched revision, the result is recorded and logged without changing the order or publishing a transition.

## Read current state and search snapshots

[GetOrderQueryHandler](../src/orders/usecase/queries/get_order.rs) reads the current state from PostgreSQL. [SearchOrdersQueryHandler](../src/orders/usecase/queries/search_orders.rs) reads an [OrderSearchProjection](../src/orders/domain/order_search_projection.rs) from Elasticsearch that may lag behind a commit. These are separate read paths with different consistency guarantees.

The [relay](../src/outbox/relay.rs) publishes before committing the processed markers. A failed commit can result in duplicate delivery. The [consumer](../src/orders/api/kafka/order_event.rs) checks the event type, key and snapshot. The [indexer](../src/orders/repository/elasticsearch/orders_repository.rs) uses the order revision as the external document version so stale deliveries cannot overwrite newer results.

## Verify the rules without infrastructure

```sh
cargo test --locked -p orders_service --lib orders::domain::
cargo test --locked -p orders_service --features container-tests --test container service_lifecycle::openapi_
```

The second filter selects only the two OpenAPI tests in the container test binary. Both commands run without Docker. [Database and HTTP scenarios](../tests/container/orders_flow.rs) and [Kafka projection scenarios](../tests/container/orders_projection.rs) require Docker.
