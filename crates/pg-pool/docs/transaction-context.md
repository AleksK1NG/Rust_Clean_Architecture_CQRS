# Using repositories without a transaction parameter

[pg-pool](../README.md) · [Complete example](../examples/transaction_context.rs)

Enable `transaction-context` and add `macros` for the attributes. Compare the three methods on the same `Service`.

```sh
cargo run -p pg-pool --example transaction_context --features macros,transaction-context
```

For each of `manual`, `scope` and `attribute` the program first prints `rollback | stock=1, reservations=0`, then `commit | stock=0, reservations=1`. The stock check catches a repository that writes outside the transaction.

## 1. Share a pool across repositories

```rust
let inventory = Inventory(pool.clone());
let reservations = Reservations(pool.clone());
```

Cloning a `DbPool` preserves its identity. Creating a second pool with identical settings produces a different pool.

## 2. Decide what can run outside a transaction

Use `executor()` for a read or write that can run independently.

```rust
use pg_pool::DbExecutorExt;

let db = self.pool.executor();

db.execute(RESERVE, &[&reservation_id, &item_id]).await?;
```

If the current task has an active transaction on this pool, the statement uses its connection. Otherwise, each statement borrows a connection for one operation. Two such writes can commit independently.

For operations that require an active transaction, request it explicitly.

```rust
let db = self.pool.transaction_executor()?;

let row = db.query_one(LOCK_STOCK_SQL, &[&item_id]).await?;
```

Without an active transaction the call returns `TransactionRequired` before sending SQL. Use this for `SELECT FOR UPDATE` and writes that must commit together. An executor obtained during an active transaction remains bound to it. Obtain a fresh executor after the transaction ends.

## 3. Choose where to open the transaction

### Manual control

A service can install the scope around a request handler.

```rust
pg_pool::context::scope(next.run(request)).await
```

In Orders we put `#[pg_pool::transaction_context]` on a command or a worker operation. Entering the scope makes no call to PostgreSQL. A nested scope preserves the existing transaction.

```rust
let quantity = self.inventory.quantity(item_id).await?;
anyhow::ensure!(quantity > 0, "out of stock");

let tx = self.pool.start_transaction().await?;

self.inventory.take_one(item_id).await?;

self.reservations.reserve(item_id, reservation_id).await?;

tx.commit().await?;
```

The preliminary read uses autocommit. Another buyer can still take the last item. The conditional `UPDATE ... WHERE quantity > 0` and the affected row count prevent a double reservation.

Call `tx.rollback().await?` to wait for confirmation. If the task is canceled or returns early through `?` with an unfinished transaction, the library discards the connection. Explicit rollback on frequent, expected rejections lets the pool reuse the session.

### A managed block

```rust
self.pool.transaction_scope(async {
    self.inventory.take_one(item_id).await?;

    self.reservations.reserve(item_id, reservation_id).await
}).await
```

The pool installs a scope automatically. Return an error from the block to make the manager wait for rollback.

### An attribute

```rust
#[pg_pool::transactional(pool = self.pool)]
async fn reserve(&self, item_id: i32, reservation_id: i32) -> anyhow::Result<()> {
    self.inventory.take_one(item_id).await?;

    self.reservations.reserve(item_id, reservation_id).await
}
```

Without a `tx` argument the macro wraps the method in `transaction_scope_with`. With `tx = tx` it calls `in_transaction_with` and makes a borrowed transaction available in the method body. Pass that borrow to every participating repository. Mixing these approaches can allow an independent write.

## 4. Pass the application deadline

`tokio-async-context` and `pg-pool` work independently. To share the time budget, pass the absolute deadline from an installed request context.

```rust
use pg_pool::TransactionOptions;

let options = TransactionOptions::new().deadline(tokio_async_context::deadline());

pool.transaction_scope_with(options, async {
    inventory.take_one(item_id).await?;

    reservations.reserve(item_id, reservation_id).await
}).await
```

This captures the deadline at the time of the call. The outer `run_with_timeout` still observes later changes. Cancellation after sending COMMIT cannot guarantee rollback. See [lost connections](transactions.md#lost-connections).

## 5. Check task boundaries

| Situation | Outcome |
| --- | --- |
| Ordinary nested `.await` | The callee sees the current transaction. |
| `start_transaction` outside a scope | `TransactionContextMissing` |
| A second start before the first transaction ends | `TransactionAlreadyActive` |
| A contextual query through another pool | `TransactionPoolMismatch` |
| Overlapping queries on the same contextual transaction | `TransactionBusy`. Wait for the first query to finish. |
| SQL error or interrupted query in an active transaction | Rollback is required. Commit returns `RollbackRequired`. |
| Reusing an expired executor | `TransactionClosed` |
| `tokio::spawn` or `tokio_async_context::spawn` | The new task has no parent transaction. A fresh `executor()` can run a separate statement. |
| Explicit `pool.acquire()` | A separate checkout that can time out if the pool is full. |

For atomic changes, call repositories sequentially in the same task. To pipeline independent statements on one connection, see the [explicit transaction with try_join!](../examples/try_join_transaction.rs).
