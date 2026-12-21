# Choosing a transaction boundary in a microservice

[pg-pool](../README.md) · [Transactions in Orders](../../../documentation/transactions.md) · [Options and errors](transactions.md) · [Query results](queries.md)

A buyer wants the last item in stock. The service decrements the quantity and inserts a reservation. If the insert fails, the next buyer should still be able to reserve the item. The two writes need a single commit.

There are two decisions to make. How does a repository find the transaction? Who decides whether to commit?

| Approach | What the repository receives | Who finishes the transaction | A good fit |
| --- | --- | --- | --- |
| Explicit transaction | `&DbTransaction` | Application code | Control over borrowing or savepoints |
| `in_transaction` | `&DbTransaction` | Manager, based on the block's `Result` | Part of a method with existing transaction parameters |
| `#[transactional(pool = self.pool, tx = tx)]` | `&DbTransaction` | Manager, based on the method's `Result` | One explicit transaction for the whole method |
| `#[transaction_context]` | Current session through the pool | Application code | Preparation before checkout or a commit before reporting an error |
| `transaction_scope` | Current session through the pool | Manager, based on the block's `Result` | A short atomic section |
| `#[transactional(pool = self.pool)]` | Current session through the pool | Manager, based on the method's `Result` | One contextual transaction for the whole method |

## Running the examples

Run the commands from the workspace root with a [disposable PostgreSQL database](../README.md#2-choose-a-disposable-local-database) and permission to create temporary tables. If you have the isolated setup from the [Orders guide](../../../documentation/transactions.md#local-checks), use its direct port and local credentials.

```sh
export PGHOST=127.0.0.1 PGPORT=25432 PGUSER=orders PGDATABASE=orders PGPASSWORD=orders
```

The [configuration](../examples/common/config.rs) reads the environment. The [inventory fixture](../examples/common/inventory.rs) limits the pool to one connection so `pg_temp.stock` and `pg_temp.reservations` remain visible across transactions. PgBouncer in transaction mode can switch server sessions. Use persistent tables and migrations in a service.

Each run starts with one unit of item 7. Reservation ID −1 violates `CHECK (id > 0)`. The example verifies the PostgreSQL error code and reads both tables after rollback. It then reserves the item with ID 1. Each mode should report these two results.

```text
rollback | stock=1, reservations=0
commit | stock=0, reservations=1
```

To use all six approaches from the workspace root, add this dependency.

```toml
[dependencies]
pg-pool = { path = "crates/pg-pool", features = ["macros", "transaction-context"] }
```

The explicit API works without either feature. Attributes require `macros` and contextual execution requires `transaction-context`. Import `pg_pool::DbExecutorExt` for SQL queries. Each section links to a complete program with its own assertions.

## 1. Manage an explicit transaction

[transaction_explicit](../examples/transaction_explicit.rs) calls two [repositories](../examples/common/repositories.rs) that accept `tx: &DbTransaction<'_>`.

```sh
cargo run --locked -p pg-pool --example transaction_explicit
```

```rust
async fn reserve(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
    let mut conn = self.pool.acquire().await?;

    let tx = conn.begin().await?;

    Inventory.take_one(&tx, item_id).await?;

    Reservations.reserve(&tx, item_id, reservation_id).await?;

    tx.commit().await?;

    Ok(())
}
```

[DbConnection::begin](../src/connection.rs) borrows the connection for the transaction's lifetime. Rust prevents the borrow from outliving its owner. Both `commit(self)` and `rollback(self)` consume the [DbTransaction](../src/db_transaction.rs). The `conn` binding still holds the checkout until it goes out of scope.

An early return through `?` leaves the driver to initiate rollback when the transaction drops. Use `tx.rollback().await?` to wait for confirmation. Explicit borrowing makes the executor visible at each call and supports [savepoints](../examples/transaction_savepoints.rs). It also adds a parameter throughout the call chain.

## 2. Limit an explicit transaction to a block

The [transaction_scope example](../examples/transaction_scope.rs) uses the `in_transaction` method.

```sh
cargo run --locked -p pg-pool --example transaction_scope
```

```rust
async fn reserve(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
    self.pool
        .in_transaction(async |tx| {
            Inventory.take_one(tx, item_id).await?;

            Reservations.reserve(tx, item_id, reservation_id).await?;

            Ok(())
        })
        .await
}
```

The [manager](../src/connection.rs) acquires a connection, starts a transaction and passes a borrowed `tx` to the closure. It commits on success and waits for rollback on error. Keep external calls and lengthy calculations before the block. The manager owns the transaction, so neither repository can commit half the work.

A nested `in_transaction` tries to acquire a separate connection. With a one-connection pool this can time out. Pass the original borrow to nested operations.

## 3. Use an explicit transaction for the whole method

[transaction_macro](../examples/transaction_macro.rs) keeps the same repository signatures.

```sh
cargo run --locked -p pg-pool --example transaction_macro --features macros
```

```rust
#[pg_pool::transactional(pool = self.pool, tx = tx)]
async fn reserve(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
    Inventory.take_one(tx, item_id).await?;

    Reservations.reserve(tx, item_id, reservation_id).await
}
```

The [macro](../../pg-pool-macros/src/lib.rs) uses `in_transaction_with`. The `tx = tx` argument names the asynchronous closure parameter, making `tx` available inside the method. The manager follows the same completion rules as in the previous example. Use this for a short method where each step belongs inside the transaction. An HTTP call at the start would hold the connection while waiting for a response.

## 4. Start and finish a contextual transaction manually

The [transaction_context program](../examples/transaction_context.rs) runs all three remaining methods, resetting the data for each. Look for `manual`, `scope` and `attribute` in the output.

```sh
cargo run --locked -p pg-pool --example transaction_context --features macros,transaction-context
```

Give both repositories clones of the same pool. [Inventory::take_one](../examples/transaction_context.rs) requires an active transaction. For comparison, `Reservations::reserve` uses `executor()` to join the current transaction. In Orders, both repositories use `transaction_executor()?` for writes that must commit together.

```rust
#[transaction_context]
async fn manual(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
    let quantity = self.inventory.quantity(item_id).await?;
    anyhow::ensure!(quantity > 0, "out of stock");

    let tx = self.pool.start_transaction().await?;

    self.inventory.take_one(item_id).await?;

    if let Err(error) = self.reservations.reserve(item_id, reservation_id).await {
        tx.rollback().await?;

        return Err(error);
    }

    tx.commit().await?;

    Ok(())
}
```

The attribute installs an [empty scope](../src/context.rs). The initial autocommit read can race with another buyer. The conditional `UPDATE ... WHERE quantity > 0` and the affected row count protect the last unit. Both writes use the same session.

Manual control lets you prepare data before checkout, roll back expected rejections and commit before an external call. The [Billing reconciler](../../../src/orders/usecase/billing/reconcile_billing_operation.rs) commits the claim, calls the provider and opens another transaction to save the outcome. If the order has changed, it commits the provider result before returning an error for manual reconciliation.

Dropping the guard before completion discards the session. A worker that polls an empty queue frequently should explicitly roll back to reuse the connection.

## 5. Limit a contextual transaction to a block

[Service::scoped](../examples/transaction_context.rs) prints results labeled `scope`.

```sh
cargo run --locked -p pg-pool --example transaction_context --features macros,transaction-context
```

```rust
async fn scoped(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
    self.pool
        .transaction_scope(async {
            self.inventory.take_one(item_id).await?;

            self.reservations.reserve(item_id, reservation_id).await
        })
        .await
}
```

[transaction_scope_with](../src/context.rs) installs the scope, opens the transaction and awaits the future. Each repository obtains an executor through the shared pool. Use this after preparation when `Ok` always means commit and `Err` always requires rollback. Catching a business error and returning `Ok` asks the manager to commit the earlier writes.

A second start in an active scope returns `TransactionAlreadyActive`. A nested method can call a repository directly to participate in the current transaction.

## 6. Use a contextual transaction for the whole method

[Service::attributed](../examples/transaction_context.rs) prints results labeled `attribute`.

```sh
cargo run --locked -p pg-pool --example transaction_context --features macros,transaction-context
```

```rust
#[transactional(pool = self.pool)]
async fn attributed(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
    self.inventory.take_one(item_id).await?;

    self.reservations.reserve(item_id, reservation_id).await
}
```

Without a `tx` argument the macro selects `transaction_scope_with`. The transaction is active from the first line of the body. This fits short commands with a uniform completion rule. For a method that waits for Catalog, move preparation outside the method or choose approach 4 or 5.

## Applying these examples to a service

- Create the pool once. In [Orders](../../../src/app/dependencies.rs), commands and adapters share one `Arc<DbPool>`. Two pools pointing to the same address have different identities. An explicit `conn.begin()` leaves the task-local context untouched.
- Use `executor()` for independent reads. For `FOR UPDATE` and related writes, `transaction_executor()?` rejects a missing transaction with `TransactionRequired` and a different pool with `TransactionPoolMismatch`. Obtain a fresh executor after commit.
- Run contextual statements sequentially. Overlap can produce `TransactionBusy`. Canceling a query can require rollback. A spawned task needs its own transaction boundary. The [try_join! example](../examples/try_join_transaction.rs) uses an explicit borrow.
- Managed operations return `Result<T, E>` with `E: From<DbError> + Into<anyhow::Error>`. A successful rollback preserves the original error. `DbError::Rollback` carries both errors if rollback also fails. The manager never retries. Reconcile `CommitOutcomeUnknown` by operation ID.
- [TransactionOptions](../src/options.rs) controls isolation, access mode and local timeouts. Use `begin_with` or `in_transaction_with` for explicit transactions, and `start_transaction_with` or `transaction_scope_with` for contextual ones. A deadline check before commit cannot cancel a commit already sent to the server.
- For external delivery, follow the [Orders outbox](../../../src/outbox/relay.rs). Store the event with the aggregate change and publish it in a separate worker. Consumers must handle redelivery. The [service guide](../../../documentation/transactions.md#local-checks) lists failure scenarios and expected database states.
