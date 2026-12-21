# Transaction options, errors and savepoints

[pg-pool](../README.md) · [Transaction context](transaction-context.md)

## Two writes and one commit

Validate the input and fetch any external data first. Then open the transaction and pass the same `&tx` to both repositories. Use `?` to propagate a failure of the second write.

```sh
cargo run -p pg-pool --example multiple_repositories
cargo run -p pg-pool --example rollback
```

The [two-repository example](../examples/multiple_repositories.rs) verifies that one reservation exists and stock is zero. The [rollback example](../examples/rollback.rs) compares explicit rollback with an early return on error. In both cases only the original row remains.

Managed transactions require `Result<T, E>` where `E: From<DbError> + Into<anyhow::Error>`. Both `DbError` and `anyhow::Error` work. If Rust cannot infer the error type of a closure, finish it with `Ok::<_, DbError>(output)`. A successful rollback preserves the application error. If rollback also fails, `DbError::Rollback` carries both causes. The manager never retries the operation automatically.

## Choose transaction settings

```rust
use pg_pool::{IsolationLevel, TransactionOptions};
use std::time::Duration;

let options = TransactionOptions::new()
    .isolation(IsolationLevel::RepeatableRead)
    .lock_timeout(Duration::from_millis(450))
    .statement_timeout(Duration::from_secs(2));

let mut conn = pool.acquire().await?;

let tx = conn.begin_with(options).await?;
```

```sh
cargo run -p pg-pool --example transaction_options
cargo run -p pg-pool --example transaction_read_only
```

The [options example](../examples/transaction_options.rs) checks the `repeatable read` isolation level and a lock timeout of `450ms`. The [read-only example](../examples/transaction_read_only.rs) checks that the server rejects a write. Both exit silently on success.

- `begin()` explicitly requests read-write access. `begin_read_only()` limits the session to reads for this transaction, even on the primary.
- The server supplies the default isolation level. Choose `RepeatableRead` for a consistent snapshot across reads. With `Serializable`, handle serialization conflicts in the application.
- `statement_timeout` limits each statement. `lock_timeout` limits each attempt to acquire a lock. Both settings are local to the transaction. Zero disables the corresponding limit.
- A `deadline` bounds connection checkout, startup and the body of a managed transaction. The remaining budget caps the statement timeout at startup. The manager checks the deadline again before committing. For manual transactions, pass the deadline to `pool.acquire_until(deadline)` and bound the caller's work too. The library leaves a commit already in flight to finish.

`in_transaction_with`, `start_transaction_with` and `transaction_scope_with` accept these settings. In an attribute, pass `options = self.options`. An explicit `read_only = true` or `isolation = RepeatableRead` overrides the corresponding field.

## Roll back part of a transaction

```sh
cargo run -p pg-pool --example transaction_savepoints
```

The [savepoint example](../examples/transaction_savepoints.rs) rolls back the first insert, keeps the second and finds only ID 2 after the outer commit.

```rust
let mut tx = conn.begin().await?;

let savepoint = tx.savepoint().await?;

savepoint.execute(INSERT_SQL, &[&item_id]).await?;

savepoint.release().await?;

tx.commit().await?;
```

Call `rollback` on the savepoint to discard the changes since its creation. After `release`, rolling back the outer transaction still undoes those changes. Use a savepoint inside an explicit transaction. A nested call to `pool.in_transaction` acquires another connection and can wait on a lock held by its caller.

## Lost connections

If PostgreSQL rejects a statement, inspect `DbError::sql_state()`. Losing the connection before the server acknowledges a commit can produce `CommitOutcomeUnknown`. Check the stored state by operation ID before retrying. If the caller drops the future, there is no receiver for that error.

An HTTP timeout alone cannot tell you whether the transaction committed. A rollback cannot retract a message already sent to another system.

## Multiple queries

With an explicitly borrowed transaction, `try_join!` can send independent statements without waiting for each response in turn. PostgreSQL still processes them sequentially. Wait for all required operations before committing.

Run SQL sequentially on a contextual transaction. A spawned task has its own execution context and does not inherit the transaction. See the [example with several connections](../examples/spawn_multiple_connections.rs).
