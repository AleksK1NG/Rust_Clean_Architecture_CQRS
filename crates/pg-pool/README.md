# pg-pool

[Migration from 0.1](docs/migration-0.2.md) · [Six approaches in a microservice](docs/microservice.md)

[Query results](docs/queries.md) · [Transaction context](docs/transaction-context.md) · [Transaction options and recovery](docs/transactions.md)

## Six transaction styles in four examples

A buyer reserves the last item in stock. If the reservation fails, the stock must remain available. Four standalone programs demonstrate six ways to make the two changes atomic. They share the [inventory fixture](examples/common/inventory.rs) and run independently of Orders.

1. Set the PostgreSQL variables in [Getting started](#getting-started). Use a disposable direct connection.
2. Run any of these commands from the workspace root. Each program creates temporary inventory tables.
3. For each style the first reservation violates a constraint. Look for `rollback | stock=1, reservations=0`.
   The second reservation succeeds and prints `commit | stock=0, reservations=1`.

| Example | Transaction boundary | Run |
| --- | --- | --- |
| [Explicit](examples/transaction_explicit.rs) | `pool.acquire()`, `conn.begin()`, `tx.commit()` | `cargo run -p pg-pool --example transaction_explicit` |
| [Closure](examples/transaction_scope.rs) | `pool.in_transaction(…)` | `cargo run -p pg-pool --example transaction_scope` |
| [Attribute](examples/transaction_macro.rs) | `#[transactional(pool = self.pool, tx = tx)]` | `cargo run -p pg-pool --example transaction_macro --features macros` |
| [Task-local](examples/transaction_context.rs) | Manual, scoped and attributed calls with no tx argument | `cargo run -p pg-pool --example transaction_context --features macros,transaction-context` |

Explicit and closure-based calls pass the same borrowed transaction to every repository.
In contextual mode inject clones of one pool. Import `DbExecutorExt` and use `pool.executor()` for ordinary
queries. It selects the active contextual transaction or uses autocommit. Use `pool.transaction_executor()?`
for locks or writes that must be part of a transaction. An explicit `conn.begin()` never installs a task-local session.

For manual contextual control, install `pg_pool::context::scope(handler)` at request entry or use `#[transaction_context]`.
Open the transaction with `pool.start_transaction().await?` and finish with `tx.commit().await?` or `tx.rollback().await?`.
For automatic completion, use `pool.transaction_scope(async { … })` or `#[transactional(pool = self.pool)]`.
A managed block commits on success and rolls back on error. An interrupted contextual transaction discards the connection.
A lost commit acknowledgement can mean the write succeeded. Reconcile before retrying.

Nested contextual starts, overlapping commands and a different pool return errors.
Spawned tasks have no current transaction. A new contextual executor in such a task uses autocommit.
For explicit pipelining, see [try_join!](examples/try_join_transaction.rs).

Use [transaction options](examples/transaction_options.rs) for isolation and timeouts,
[read-only mode](examples/transaction_read_only.rs) to reject writes, and
[savepoints](examples/transaction_savepoints.rs) to undo part of an explicit transaction.
For an independent statement see [autocommit](examples/transaction_without_context.rs).

Import `DbExecutorExt` to run fixed, parameterized SQL with the session's prepared statement cache.
Use [native Row](examples/query_native.rs), [TryFrom<&Row>](examples/query_typed.rs) or
[derived PgRow](examples/query_derive.rs). Typed calls are `query_as`, `query_one_as` and `query_opt_as`.
`query_scalar` decodes column zero and `exists` expects a single boolean.

## Low-level API

The examples below show the explicit interface, which is still available in 0.2. The [Orders service](../../documentation/transactions.md) uses contextual transactions.

Borrow **`&conn` for a standalone query** or **`&tx` for work that must commit together**. The caller chooses the execution mode. The repository prepares and runs the same SQL in either mode.

```rust
let mut conn = db_pool.get_conn().await?;
let autocommit_label = item_repository.label(&conn, 1).await?;

let tx = db_pool.begin(&mut conn).await?;
let transaction_label = item_repository.label(&tx, 1).await?;

tx.commit().await?;
```

Start with [setup](#getting-started), follow the [repository walkthrough](#dbexecutor-and-repositories), or go directly to [Tokio tasks](#async-and-concurrency). The [examples index](#examples-reference) lists the low-level programs, and the [transaction comparison](docs/microservice.md) covers the six styles above. Code excerpts use the imports and fixtures in the linked files.

## Architecture of the explicit API

```text
Use case                 owns the checkout and decides when to commit
    | &conn or &tx
Repository               accepts &dyn DbExecutor or &DbTransaction
    | db_executor.as_conn()
pg-pool                  DBTxConn dispatches SQL on the borrowed session
    |
deadpool-postgres        manages checkouts and cached statements
    |
tokio-postgres           sends requests and decodes PostgreSQL responses
    |
PostgreSQL               executes statements and holds row locks
```

This crate owns pool configuration, routing, transaction timeouts and the executor interface. The two driver crates are external dependencies. See [the public exports](src/lib.rs) and [the executor implementations](src/db_executor.rs).

| Type | Owner and lifetime |
| --- | --- |
| `DbPool` | One endpoint, checked by `connect`. Cloning the handle shares the pool. |
| `DbPools` | Two pools opened lazily for writer and reader endpoints. |
| `Object` | An owned checkout. Dropping it returns the connection to its pool. |
| `DbTransaction<'_>` | Returned by `DbPool::begin`. Borrows a checkout exclusively until commit, rollback or drop. |
| `Transaction<'_>` | The deadpool transaction returned by `DbPools::begin_write` and `begin_read`. |
| `DbExecutor` | Shared interface implemented by all three values above that execute SQL. |
| `DBTxConn<'_>` | A short-lived, copyable query handle. Each copy uses the same session. |

```text
pool
  +-- conn (owned checkout)
        +-- tx (borrows conn)
              +-- &tx -> inventory
              +-- &tx -> reservations
              +-- commit(self) or rollback(self)
        +-- conn available again
```

## Getting started

### 1. Add the dependency

From a workspace package at the repository root, use the local path below. Adjust the path if you copy this crate. The examples use Rust 2024 and the crate targets Rust 1.99 or later.

```toml
[dependencies]
pg-pool = { path = "crates/pg-pool" }
tokio = { version = "1.54", features = ["macros", "rt"] }
anyhow = "1"
```

The default feature set is empty. Enable `with-uuid`, `with-chrono` and `with-json` when those column types are used. Add `features = ["migrations", "metrics", "tls"]` to the `pg-pool` entry for SQLx migrations, Prometheus collection and rustls respectively. Select only what you use. This crate already declares the extra example dependencies in [Cargo.toml](Cargo.toml).

### 2. Choose a disposable local database

Use an existing writable PostgreSQL database and a role allowed to create temporary tables. Use a direct connection for these examples. They rely on session state and use local, non-TLS settings. Set `PGPASSWORD` in your environment using your local secret manager. The sample names below must match your local setup.

```sh
export PGHOST=localhost
export PGPORT=5432
export PGDATABASE=pg_pool_tutorial
export PGUSER=pg_pool_tutorial

cargo run -p pg-pool --example basic_connection
```

Run the commands from the workspace root. The program reports the database name and pool status. Other examples seed their own data. Most use temporary tables, which disappear when PostgreSQL closes the session. A returned checkout can retain session state until then. Run each program as its own process.

**Exception** — [row_locking](examples/row_locking.rs) needs CREATE permission in `public`. It creates a table named `public.pg_pool_demo_<transaction_id>` so both sessions can see it. It attempts cleanup even on query errors. An interrupted process or a lost connection can leave that table behind.

#### Start a disposable database with Docker

If you need a local instance, choose an unused port and run the following in one terminal. The command generates a temporary password for this instance.

```sh
export PGHOST=127.0.0.1 PGPORT=55438 PGUSER=example PGDATABASE=pool_examples
export PGPASSWORD="$(openssl rand -hex 16)"

docker run --rm --detach --name pg-pool-guide \
  --publish "127.0.0.1:$PGPORT:5432" \
  --env POSTGRES_USER="$PGUSER" --env POSTGRES_DB="$PGDATABASE" \
  --env POSTGRES_PASSWORD="$PGPASSWORD" postgres:18.7-alpine

docker exec pg-pool-guide pg_isready -U "$PGUSER" -d "$PGDATABASE"
```

Wait for `accepting connections`, repeating the last command if needed. Keep these environment variables for the examples. To check the behavior outside a transaction, run [transaction_without_context](examples/transaction_without_context.rs).

```sh
cargo run -p pg-pool --example transaction_without_context --features transaction-context
```

The program reads 42 and verifies that the strict executor returns `TransactionRequired`. When you finish the examples, stop the disposable container. Docker removes its data on exit.

```sh
docker stop pg-pool-guide
unset PGPASSWORD
```

### 3. Build the pool once

[Connection settings](examples/common/config.rs) read the three required variables and default the host and port. The sample pool allows four checkouts, enough for the two-session exercises.

```rust
//! Connection settings shared by the standalone examples.
use pg_pool::PostgresConfig;
use std::env;

/// Use a dedicated tutorial database. Never print the password.
pub fn config() -> anyhow::Result<PostgresConfig> {
    Ok(PostgresConfig {
        host: env::var("PGHOST").unwrap_or_else(|_| "localhost".into()),
        port: env::var("PGPORT").unwrap_or_else(|_| "5432".into()).parse()?,
        dbname: env::var("PGDATABASE")?,
        user: env::var("PGUSER")?,
        password: env::var("PGPASSWORD")?,
        ssl_mode: Default::default(),
        ca_cert_path: None,
        max_connections: 4,
        acquire_timeout_ms: 2000,
        connect_timeout_ms: 3000,
        statement_timeout_ms: 5000,
    })
}
```

[The shared entry point](examples/common/mod.rs) calls `DbPool::connect` once per program. An application should build its pool during startup and pass a clone or an `Arc<DbPool>` to its services. Each call to `connect` creates a separate pool.

```rust
let db_pool = common::pool().await?;
db_pool.check_writable(std::time::Duration::from_secs(3)).await?;

// Keep a cached statement on the connection that prepared it.
let conn = db_pool.get_conn().await?;
let query_handle = conn.as_conn();
let database_name_statement = query_handle.prepare_cached("SELECT current_database()").await?;

let database_row = query_handle.query_one(&database_name_statement, &[]).await?;
eprintln!("Connected to {}", database_row.try_get::<_, String>(0)?);

drop(conn);

eprintln!("Pool status {:?}", db_pool.pool_status());
db_pool.close();
```

The startup ping checks connectivity. `check_writable` also checks whether the endpoint accepts writes. Borrow a session for the query, read the result, then release the checkout. Only close the pool when the application is finished using it.

## Basic database operations

[CRUD](examples/crud.rs) uses [a temporary fixture](examples/common/items.rs) with one draft item. Keep the checkout that created the table for the entire example. The example uses `pg_temp` explicitly so operations refer to this session's table.

1. Prepare an insert with explicit PostgreSQL parameter types. Bind values separately from the SQL text.
2. Read the inserted row with `RETURNING`. Decode columns with `try_get` so type errors propagate.
3. List the two rows. Update one label and check the affected count.
4. Delete the item and verify that a lookup now yields `None`.

```rust
//! Insert, read, update and delete an item with bound parameters.
mod common;
#[path = "common/items.rs"]
mod items;
use pg_pool::{DbExecutor, tokio_postgres::types::Type};

#[derive(Debug)]
struct Item {
    id: i32,
    label: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    // RETURNING gives the inserted row to the caller.
    let query_handle = conn.as_conn();
    let insert_item_statement = query_handle
        .prepare_typed_cached("INSERT INTO pg_temp.demo_items VALUES ($1, $2) RETURNING id, label", &[Type::INT4, Type::TEXT])
        .await?;

    let inserted_item_row = query_handle.query_one(&insert_item_statement, &[&2_i32, &"second"]).await?;
    let inserted_item = Item {
        id: inserted_item_row.try_get("id")?,
        label: inserted_item_row.try_get("label")?,
    };

    let list_items_statement = query_handle.prepare_cached("SELECT id FROM pg_temp.demo_items ORDER BY id").await?;
    let item_rows = query_handle.query(&list_items_statement, &[]).await?;
    anyhow::ensure!(item_rows.len() == 2 && inserted_item.label == "second");

    let update_label_statement = query_handle.prepare_cached("UPDATE pg_temp.demo_items SET label = $2 WHERE id = $1").await?;
    let updated_row_count = query_handle.execute(&update_label_statement, &[&inserted_item.id, &"changed"]).await?;
    anyhow::ensure!(updated_row_count == 1 && items::label(&conn, inserted_item.id).await? == "changed");

    let delete_item_statement = query_handle.prepare_cached("DELETE FROM pg_temp.demo_items WHERE id = $1").await?;
    let deleted_row_count = query_handle.execute(&delete_item_statement, &[&inserted_item.id]).await?;
    anyhow::ensure!(deleted_row_count == 1);

    // A missing row is a normal result for query_opt.
    let find_item_statement = query_handle.prepare_cached("SELECT id FROM pg_temp.demo_items WHERE id = $1").await?;
    let deleted_item_row = query_handle.query_opt(&find_item_statement, &[&inserted_item.id]).await?;
    anyhow::ensure!(deleted_item_row.is_none());

    eprintln!("Inserted {inserted_item:?}, updated it and verified deletion");

    Ok(())
}
```

| Method | Expected result | Common mistake |
| --- | --- | --- |
| `prepare_cached` | A statement cached on the current connection | Reusing it on a different checkout |
| `prepare_typed_cached` | A statement with explicit input types | Binding a Rust integer of the wrong width |
| `query` | Zero or more rows in memory | Collecting a large export at once |
| `query_one` | Exactly one row | Treating a missing row as an empty result |
| `query_opt` | `None` or one row | Forgetting that multiple rows are an error |
| `execute` | Affected row count | Assuming zero affected rows raises an error |

## DbExecutor and repositories

### 1. Define the contract

[The repository example](examples/repository.rs) uses `async-trait` to store a repository behind `Arc<dyn ItemRepository>`. The executor argument has one concrete signature for dynamic dispatch. A generic method taking `impl Into<DBTxConn<'_>>` cannot be dispatched through that trait object. Rust also requires an explicit conversion at a call site expecting a concrete `DBTxConn`.

```rust
//! Call a single repository through both supported execution modes.
mod common;
#[path = "common/items.rs"]
mod items;
use async_trait::async_trait;
use pg_pool::DbExecutor;
use std::sync::Arc;

#[async_trait]
trait ItemRepository: Send + Sync {
    async fn label(&self, db_executor: &dyn DbExecutor, item_id: i32) -> anyhow::Result<String>;
}

struct PgItems;

#[async_trait]
impl ItemRepository for PgItems {
    async fn label(&self, db_executor: &dyn DbExecutor, item_id: i32) -> anyhow::Result<String> {
        items::label(db_executor, item_id).await
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let item_repository: Arc<dyn ItemRepository> = Arc::new(PgItems);
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    // Read through the pooled object before taking its mutable borrow.
    let autocommit_label = item_repository.label(&conn, 1).await?;

    let tx = db_pool.begin(&mut conn).await?;
    let transaction_label = item_repository.label(&tx, 1).await?;

    tx.commit().await?;

    anyhow::ensure!(autocommit_label == transaction_label);
    eprintln!("Autocommit {autocommit_label}, transaction {transaction_label}");

    Ok(())
}
```

### 2. Put SQL inside the adapter

Here is the [label helper](examples/common/items.rs) used by `PgItems`. Calling `as_conn` borrows an existing session. It neither contacts the pool nor starts a new transaction.

```rust
pub async fn label(db_executor: &dyn DbExecutor, item_id: i32) -> anyhow::Result<String> {
    let query_handle = db_executor.as_conn();
    let item_label_statement = query_handle.prepare_cached("SELECT label FROM pg_temp.demo_items WHERE id = $1").await?;

    let item_row = query_handle.query_one(&item_label_statement, &[&item_id]).await?;

    Ok(item_row.try_get(0)?)
}
```

### 3. Migrate existing callers

| Previously | With the new repository signature |
| --- | --- |
| `item_repository.label(DBTxConn::from(&conn), 1)` | `item_repository.label(&conn, 1)` |
| `item_repository.label(tx.as_conn(), 1)` | `item_repository.label(&tx, 1)` |
| `fn read(query_handle: DBTxConn<'_>)` | `fn read(db_executor: &dyn DbExecutor)` |

Update both the trait and its implementations together. Existing low-level callers can keep using `DBTxConn::from(&conn)`, `tx.as_conn()` and the `DBTxConn::Conn` and `DBTxConn::Tx` variants. The library keeps these APIs available. The repository signature change requires its callers to recompile.

When a lock must survive the query, require `&DbTransaction<'_>` in the contract for a single-pool service. A standalone `SELECT FOR UPDATE` in autocommit releases its lock as soon as the statement ends.

## Transaction management

### Commit and read your own writes

In [transaction](examples/transaction.rs), the first read sees the updated label before commit. The second uses the checkout after commit and sees `ready`. The owner consumes `tx` exactly once.

```rust
let db_pool = common::pool().await?;
let mut conn = db_pool.get_conn().await?;
items::setup(&conn).await?;

let tx = db_pool.begin(&mut conn).await?;
let query_handle = tx.as_conn();
let update_label_statement = query_handle.prepare_cached("UPDATE pg_temp.demo_items SET label = $1 WHERE id = 1").await?;

query_handle.execute(&update_label_statement, &[&"ready"]).await?;
anyhow::ensure!(items::label(&tx, 1).await? == "ready");

tx.commit().await?;

let item_label = items::label(&conn, 1).await?;
anyhow::ensure!(item_label == "ready");
eprintln!("Committed label {item_label}");
```

### Choose how to roll back

[Rollback](examples/rollback.rs) demonstrates two exits. First, delete the fixture and explicitly await rollback so a rollback failure reaches the caller. Then insert two rows. The second conflicts with a primary key, so `?` returns early. Dropping the unfinished transaction initiates rollback. The example accepts only the expected SQLSTATE and checks the row count.

```rust
//! Compare an explicit rollback with dropping a transaction on an early return.
mod common;
#[path = "common/items.rs"]
mod items;
use pg_pool::{DbPool, Object, tokio_postgres::error::SqlState};

/// The second insert conflicts with the seed row. The error exits before commit.
async fn conflicting_insert(db_pool: &DbPool, conn: &mut Object) -> anyhow::Result<()> {
    let mut tx = db_pool.begin(conn).await?;

    tx.execute_batch("INSERT INTO pg_temp.demo_items VALUES ($1, 'new')", &[&[&2_i32], &[&1_i32]])
        .await?;

    tx.commit().await?;

    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let tx = db_pool.begin(&mut conn).await?;
    tx.as_conn().batch_execute("DELETE FROM pg_temp.demo_items").await?;

    tx.rollback().await?;
    anyhow::ensure!(items::label(&conn, 1).await? == "draft");

    // Accept only the intended failure, then verify the first insert was undone.
    let insert_error = conflicting_insert(&db_pool, &mut conn)
        .await
        .err()
        .ok_or_else(|| anyhow::anyhow!("expected a duplicate key"))?;
    anyhow::ensure!(
        insert_error
            .downcast_ref::<pg_pool::tokio_postgres::Error>()
            .and_then(|database_error| database_error.code())
            == Some(&SqlState::UNIQUE_VIOLATION)
    );

    let item_count_row = conn.query_one("SELECT count(*) FROM pg_temp.demo_items", &[]).await?;
    anyhow::ensure!(item_count_row.try_get::<_, i64>(0)? == 1);
    eprintln!("Both rollbacks preserved only the original row");

    Ok(())
}
```

A client-side parameter error can leave a transaction committable. Return the error or roll back the entire operation. If the connection fails during commit, PostgreSQL may already have committed. Check the persisted business state before repeating a write.

### Share one transaction across repositories

[Inventory and reservations](examples/multiple_repositories.rs) both receive the same transaction. The first update succeeds only when stock is available. If reservation fails, the decrement rolls back too. The final join expects one reservation and zero units remaining.

```rust
let db_pool = common::pool().await?;
let mut conn = db_pool.get_conn().await?;

let tx = db_pool.begin(&mut conn).await?;
tx.as_conn()
    .batch_execute(
        "CREATE TEMP TABLE stock(id INT PRIMARY KEY, quantity INT);
         INSERT INTO pg_temp.stock VALUES (1, 1);
         CREATE TEMP TABLE reservations(item_id INT REFERENCES pg_temp.stock)",
    )
    .await?;

// The caller commits only after both repositories succeed.
Inventory.take_one(&tx).await?;

Reservations.reserve(&tx).await?;

tx.commit().await?;

let reservation_row = conn
    .query_one("SELECT quantity FROM pg_temp.stock JOIN pg_temp.reservations ON item_id = id", &[])
    .await?;
anyhow::ensure!(reservation_row.try_get::<_, i32>(0)? == 0);
eprintln!("One reservation, zero remaining units");
```

### Hold a lock across statements

[Row locking](examples/row_locking.rs) first commits two jobs so both sessions can see them. Each worker uses this helper.

```rust
async fn claim(tx: &DbTransaction<'_>, jobs_table: &str) -> anyhow::Result<Option<i32>> {
    let query_handle = tx.as_conn();
    let claim_job_sql = format!("SELECT id FROM {jobs_table} ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED");
    let claim_job_statement = query_handle.prepare_cached(&claim_job_sql).await?;

    let job_row = query_handle.query_opt(&claim_job_statement, &[]).await?;

    Ok(job_row.map(|job_row| job_row.try_get(0)).transpose()?)
}
```

```text
Session A                     Session B
BEGIN                         BEGIN
lock job 1                    skip job 1, lock job 2
ROLLBACK                      job 1 becomes available
                              lock job 1
                              COMMIT
```

Use `FOR UPDATE` when you need the specified row. Use `SKIP LOCKED` when another available job will do. An empty batch can mean that other workers currently hold all eligible rows. Keep lock ownership until the protected work finishes.

### Save an outbox event with the update

[Transactional outbox](examples/transactional_outbox.rs) locks one draft, checks its state, updates the label and records `ItemReady`. Only then does the caller commit. The temporary tables demonstrate atomicity. A production relay needs durable tables.

```rust
let db_pool = common::pool().await?;
let mut conn = db_pool.get_conn().await?;
items::setup(&conn).await?;

let tx = db_pool.begin(&mut conn).await?;
let query_handle = tx.as_conn();
query_handle.batch_execute("CREATE TEMP TABLE demo_events(item_id INT, event TEXT)").await?;

// The lock protects the transition until both writes finish.
let lock_item_statement = query_handle
    .prepare_cached("SELECT label FROM pg_temp.demo_items WHERE id = $1 FOR UPDATE")
    .await?;
let locked_item_row = query_handle.query_one(&lock_item_statement, &[&1_i32]).await?;
anyhow::ensure!(locked_item_row.try_get::<_, String>(0)? == "draft");

let update_item_statement = query_handle
    .prepare_cached("UPDATE pg_temp.demo_items SET label = 'ready' WHERE id = $1")
    .await?;
query_handle.execute(&update_item_statement, &[&1_i32]).await?;

let insert_event_statement = query_handle.prepare_cached("INSERT INTO pg_temp.demo_events VALUES ($1, $2)").await?;
query_handle.execute(&insert_event_statement, &[&1_i32, &"ItemReady"]).await?;

tx.commit().await?;

let item_label = items::label(&conn, 1).await?;
let outbox_row = conn.query_one("SELECT event FROM pg_temp.demo_events WHERE item_id = 1", &[]).await?;
let event_name: String = outbox_row.try_get(0)?;
anyhow::ensure!(item_label == "ready" && event_name == "ItemReady");
eprintln!("Committed {item_label} with event {event_name}");
```

A separate relay can lock a committed batch, publish, mark it processed and commit. Publication can succeed before a failed commit, so consumers must tolerate redelivery.

## Async and concurrency

Start with one question. **Must these operations commit together?** If yes, keep one transaction in one task. If the work needs its own task, move the whole use case into that task or give independent work a separate checkout.

| Need | Use | Error behavior |
| --- | --- | --- |
| Read after a dependent write | Sequential `.await?` | Stop at the failing step |
| Observe both outcomes | `tokio::join!` | Wait for both, then inspect each result |
| Pipeline independent queries with `&tx` | `tokio::try_join!` | Return on the first error, let the caller roll back |
| Run a use case independently | `tokio::spawn` with owned dependencies | Await the handle and inspect both result layers |
| Allow parallel SQL execution | Separate sessions | Separate visibility and commit boundaries |

### Sequential awaits

In the [outbox example](examples/transactional_outbox.rs), the decision depends on the locked row. Await the lock, validate the row, then write. Changing an in-memory object alone cannot change what SQL reads. Await the update before any query that needs the new value.

### Wait for both futures with join!

[Join](examples/join.rs) reads the label and counts the rows. Both futures borrow the same checkout. They run in the current Tokio task. By the time the first `?` runs on a result, both futures have finished.

```rust
let db_pool = common::pool().await?;
let conn = db_pool.get_conn().await?;
items::setup(&conn).await?;

// Both futures borrow the same session and complete in this task.
let (item_label_result, item_count_result) = tokio::join!(items::label(&conn, 1), conn.query_one("SELECT count(*) FROM pg_temp.demo_items", &[]));

let item_label = item_label_result?;
let item_count: i64 = item_count_result?.try_get(0)?;
anyhow::ensure!(item_label == "draft" && item_count == 1);
eprintln!("Found {item_count} item labelled {item_label}");
```

### Share a transaction with try_join!

[Try join](examples/try_join_transaction.rs) inserts the second item first. Now the two reads can proceed independently. Both see the same transaction's writes. The expected labels are `draft` and `ready`.

```rust
let db_pool = common::pool().await?;
let mut conn = db_pool.get_conn().await?;
items::setup(&conn).await?;

let tx = db_pool.begin(&mut conn).await?;
tx.as_conn().batch_execute("INSERT INTO pg_temp.demo_items VALUES (2, 'ready')").await?;

// Both futures borrow tx. An error exits before commit.
let (draft_label, ready_label) = tokio::try_join!(items::label(&tx, 1), items::label(&tx, 2))?;

tx.commit().await?;

anyhow::ensure!(draft_label == "draft" && ready_label == "ready");
eprintln!("Read {draft_label} and {ready_label}");
```

On error, `try_join!` drops unfinished branch futures. A request already sent to PostgreSQL can still execute. Here the propagated error drops the open transaction before commit, protecting the entire write.

### What pipelining changes

```text
Two awaits on one connection
client     send A -------- receive A   send B -------- receive B
server             run A                       run B

Concurrent polling on one connection
client     send A   send B -------- receive A -------- receive B
server                  run A            run B
```

The driver can send B before receiving A's result. PostgreSQL still executes these statements sequentially on that session. Poll order can vary. Keep dependent steps sequential. See [driver pipelining](https://docs.rs/tokio-postgres/latest/tokio_postgres/#pipelining).

### Spawn a repository call, step by step

[Spawn repository](examples/spawn_repository.rs) is the smallest example to start with. The goal is to read the database name in an independent task.

1. Store the pool and repository in `Arc`. Cloning each handle gives the task shared ownership without opening another pool.
2. Pass an `async move { ... }` block to `spawn`. The block is a future. An `async || { ... }` closure would have to be called to produce a future.
3. Acquire the checkout **inside** that block. The task owns the checkout for the duration of the query. The repository borrows it.
4. Save the `JoinHandle`. The task can run as soon as it is scheduled. Awaiting the handle retrieves its result.
5. Handle failure to join and failure of the query separately.

```rust
//! Move shared dependencies into a task and borrow a connection inside it.
mod common;
use pg_pool::DbExecutor;
use std::sync::Arc;

struct DatabaseRepository;

impl DatabaseRepository {
    async fn name(&self, db_executor: &dyn DbExecutor) -> anyhow::Result<String> {
        let query_handle = db_executor.as_conn();
        let database_name_statement = query_handle.prepare_cached("SELECT current_database()").await?;

        let database_row = query_handle.query_one(&database_name_statement, &[]).await?;

        Ok(database_row.try_get(0)?)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = Arc::new(common::pool().await?);
    let database_repository = Arc::new(DatabaseRepository);

    // Clone ownership handles. The parent keeps its own handles.
    let task_db_pool = Arc::clone(&db_pool);
    let task_database_repository = Arc::clone(&database_repository);

    let database_name_task = tokio::spawn(async move {
        let conn = task_db_pool.get_conn().await?;

        task_database_repository.name(&conn).await
    });

    // First handle task failure, then propagate a repository failure.
    let database_name_result = database_name_task.await?;
    let database_name = database_name_result?;

    eprintln!("Repository read database {database_name}");

    Ok(())
}
```

```text
parent task                         spawned task
clone pool and repository
spawn ----------------------------> owns both Arc handles
continue other work                 acquire connection
                                    database_repository.name(&conn)
                                    release connection
database_name_task.await <--------- return Result<String, ...>
```

`database_name_task.await` here has type `Result<anyhow::Result<String>, tokio::task::JoinError>`. The first `?` propagates cancellation or panic. The second propagates a pool or SQL error. In an `anyhow::Result` function the short form is `let database_name = database_name_task.await??;`. For a service-specific error, map the outer error explicitly when the inner error already has the desired type.

```rust
let order_result = order_task.await.map_err(OrdersError::internal)?;

let order = order_result?;
```

### Spawn an entire transaction

[Spawn transaction](examples/spawn_transaction.rs) transfers an owned pool handle to the task. The task acquires `conn`, starts `tx`, updates the item and commits before returning the label. If the parent also needs the pool, clone the pool handle before moving it.

```rust
let db_pool = common::pool().await?;

// The task owns the pool handle. No borrowed connection crosses spawn.
let update_item_task = tokio::spawn(async move {
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let tx = db_pool.begin(&mut conn).await?;
    tx.as_conn().batch_execute("UPDATE pg_temp.demo_items SET label = 'ready' WHERE id = 1").await?;

    tx.commit().await?;

    items::label(&conn, 1).await
});

let item_label = update_item_task.await??;
anyhow::ensure!(item_label == "ready");
eprintln!("Task committed {item_label}");
```

The borrowed transaction stays inside the task that owns its checkout. An ordinary query failure before commit propagates out of the block and triggers the usual rollback path.

### Spawn a use case

[Spawn use case](examples/spawn_usecase.rs) keeps the transaction inside `ItemService::complete`. A caller can use `item_service.complete(1).await?` directly or launch it with an owned service handle. The method itself needs no special spawning logic.

```rust
//! Move an owned service handle into a task and keep the use case independent of Tokio spawning.
mod common;
#[path = "common/items.rs"]
mod items;
use pg_pool::DbPool;
use std::sync::Arc;

struct ItemService {
    pool: DbPool,
}

impl ItemService {
    /// Complete only a draft and return the committed label.
    async fn complete(&self, item_id: i32) -> anyhow::Result<String> {
        let mut conn = self.pool.get_conn().await?;
        items::setup(&conn).await?;

        let tx = self.pool.begin(&mut conn).await?;
        let query_handle = tx.as_conn();
        let complete_item_statement = query_handle
            .prepare_cached("UPDATE pg_temp.demo_items SET label = 'ready' WHERE id = $1 AND label = 'draft'")
            .await?;

        let updated_row_count = query_handle.execute(&complete_item_statement, &[&item_id]).await?;
        anyhow::ensure!(updated_row_count == 1, "expected one draft");

        tx.commit().await?;

        items::label(&conn, item_id).await
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let item_service = Arc::new(ItemService { pool: common::pool().await? });
    let task_item_service = Arc::clone(&item_service);

    let complete_item_task = tokio::spawn(async move { task_item_service.complete(1).await });

    let item_label = complete_item_task.await??;
    anyhow::ensure!(item_label == "ready");
    eprintln!("Use case returned {item_label}");

    Ok(())
}
```

The task owns `task_item_service`. It borrows the service only while calling the method. This is why a local `&self` cannot simply replace `task_item_service` in the same block.

### Use two sessions

[Multiple connections](examples/spawn_multiple_connections.rs) checks out two objects before scheduling the tasks. It moves one **owned checkout** into each task. The first task opens its transaction after the move. The second reads its backend ID independently. On a direct PostgreSQL connection the two IDs differ.

```rust
//! Keep an independent read separate from a transaction in another task.
mod common;
use pg_pool::Object;

/// Use a second session without depending on the first task's writes.
async fn backend_id(conn: Object) -> anyhow::Result<i32> {
    let backend_id_row = conn.query_one("SELECT pg_backend_pid()", &[]).await?;

    Ok(backend_id_row.try_get(0)?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;

    // Check out both sessions before scheduling either task.
    let mut conn = db_pool.get_conn().await?;
    let reader_connection = db_pool.get_conn().await?;

    let writer_task = tokio::spawn(async move {
        let tx = db_pool.begin(&mut conn).await?;

        let query_handle = tx.as_conn();
        let backend_id_statement = query_handle.prepare_cached("SELECT pg_backend_pid()").await?;
        let backend_id_row = query_handle.query_one(&backend_id_statement, &[]).await?;

        tx.commit().await?;

        Ok::<i32, anyhow::Error>(backend_id_row.try_get(0)?)
    });

    let reader_task = tokio::spawn(backend_id(reader_connection));

    // Join both tasks even if one fails.
    let (writer_result, reader_result) = tokio::join!(writer_task, reader_task);

    let writer_pid = writer_result??;
    let reader_pid = reader_result??;
    anyhow::ensure!(writer_pid != reader_pid);

    eprintln!("Writer PID {writer_pid}, reader PID {reader_pid}");

    Ok(())
}
```

```text
                        shared pool
                      /             \
          owned checkout A         owned checkout B
                  |                        |
             writer task              reader task
              BEGIN                        |
             query A                    query B
              COMMIT                       |
                  +------ join! -----------+
```

A separate reader cannot see another transaction's uncommitted changes. A rollback in A cannot undo a write committed by B. If A holds a row lock while awaiting a task that needs the same lock, neither can progress until an error or cancellation breaks the wait. The same issue arises if every parent holds the last available checkout and waits for another.

### Start independent work while a transaction is open

Suppose the parent already has `tx` and the child only needs to read the server's database name. Using `DatabaseRepository` from the first spawn example, give the child its own checkout. Wait for both operations before propagating errors. Only the parent's update belongs to `tx`.

```rust
let task_db_pool = Arc::clone(&db_pool);
let task_database_repository = Arc::clone(&database_repository);

let database_name_task = tokio::spawn(async move {
    let conn = task_db_pool.get_conn().await?;

    task_database_repository.name(&conn).await
});

let query_handle = tx.as_conn();
let update_item_future = query_handle.batch_execute("UPDATE pg_temp.demo_items SET label = 'ready' WHERE id = 1");

let (update_item_result, database_name_result) = tokio::join!(update_item_future, database_name_task);

update_item_result?;
let database_name = database_name_result??;

tx.commit().await?;
```

Use this only when the child is independent and there is room in the pool. For a required write in the same transaction, call the second repository with `&tx` directly.

### Cancellation and lifetimes

Dropping a `JoinHandle` detaches its task. An early return from the parent can therefore leave a task running. Join all required tasks before returning. For work that may be cancelled, request cancellation with `abort` and await the handle to observe the outcome. A task may already have completed. Aborting cannot undo committed work or guarantee that a SQL command never reached PostgreSQL.

[Tokio spawn](https://docs.rs/tokio/latest/tokio/task/fn.spawn.html) requires a `Send + 'static` future and output. `Send` allows transfer between threads. `Sync` allows shared references to cross threads. `'static` here rules out borrowing a short-lived local from the parent. The task can still create local variables and borrow them internally.

The following examples intentionally **fail to compile**. Each is a separate fragment.

**Borrowing the caller.** A method's `&self` can expire before the task finishes. Move an `Arc` clone of the service or its dependencies instead.

```compile_fail
let order_task = tokio::spawn(async move {
    self.complete(1).await
});
```

**Moving an open transaction.** Moving `tx` also moves its borrow of `conn`. Even an immediate `order_task.await` does not relax the spawn bounds. Move the checkout before opening the transaction or use `try_join!`.

```compile_fail
let tx = db_pool.begin(&mut conn).await?;

let order_task = tokio::spawn(async move {
    items::label(&tx, 1).await
});
```

**Wrapping the same borrow in Arc.** The reference-counted wrapper still contains a transaction tied to the parent's checkout. Clone the pool instead.

```compile_fail
let tx = Arc::new(db_pool.begin(&mut conn).await?);
let shared_transaction = Arc::clone(&tx);

let order_task = tokio::spawn(async move {
    items::label(shared_transaction.as_ref(), 1).await
});
```

**Using a busy checkout.** Send the query through `&tx` until the transaction ends.

```compile_fail
let tx = db_pool.begin(&mut conn).await?;

let item_label = items::label(&conn, 1).await?;

tx.commit().await?;
```

**Using a consumed transaction.** After commit, borrow `&conn` for a new read.

```compile_fail
tx.commit().await?;

let item_label = items::label(&tx, 1).await?;
```

## Batch operations and streaming

| Method | Database work | Best fit |
| --- | --- | --- |
| `batch_execute` | One simple-query request with trusted SQL | Static setup and DDL |
| `DbTransaction::execute_batch` | Prepare once on cache miss, execute per parameter set | Ordered writes |
| `INSERT ... SELECT FROM UNNEST` | Bind arrays for a single execution | Bulk upserts and `RETURNING` |
| `COPY FROM STDIN` | Stream into one COPY operation | Large imports and staging |

### Repeat a statement or bind an entire batch

[Batch operations](examples/batch_operations.rs) starts with one seed row. It creates an index, inserts two rows, then updates the third and adds a fourth. Bind external values as parameters. Keep transaction control in Rust.

```rust
let db_pool = common::pool().await?;
let mut conn = db_pool.get_conn().await?;
items::setup(&conn).await?;

let mut tx = db_pool.begin(&mut conn).await?;
tx.as_conn().batch_execute("CREATE INDEX ON pg_temp.demo_items (label)").await?;

// Reuse a single statement for two ordered inserts.
let insert_items_sql = "INSERT INTO pg_temp.demo_items VALUES ($1, $2)";
let inserted_row_count = tx.execute_batch(insert_items_sql, &[&[&2_i32, &"second"], &[&3_i32, &"third"]]).await?;
anyhow::ensure!(inserted_row_count == 2);

let item_ids = vec![3_i32, 4];
let item_labels = vec!["updated", "fourth"];
anyhow::ensure!(item_ids.len() == item_labels.len());

// Send both arrays in a single request.
let query_handle = tx.as_conn();
let upsert_items_statement = query_handle
    .prepare_cached(
        "INSERT INTO pg_temp.demo_items (id, label)
         SELECT * FROM UNNEST($1::int[], $2::text[])
         ON CONFLICT (id) DO UPDATE SET label = EXCLUDED.label RETURNING id",
    )
    .await?;

let upserted_item_rows = query_handle.query(&upsert_items_statement, &[&item_ids, &item_labels]).await?;
anyhow::ensure!(upserted_item_rows.len() == 2);

tx.commit().await?;

anyhow::ensure!(items::label(&conn, 3).await? == "updated");
eprintln!("Inserted two rows, updated one and added a fourth");
```

`execute_batch` returns zero for empty input and stops at the first error. Roll back earlier writes on failure. Check array lengths before `UNNEST` because shorter arrays get padded with NULL. Deduplicate conflicting keys within a group before `ON CONFLICT DO UPDATE`. Choose chunk sizes to bound memory and wrap all chunks in one transaction when they must succeed together.

### Stream rows and COPY data

[Streaming COPY](examples/streaming_copy.rs) uses `bytes` and `futures-util` with the `sink` feature. Pin the sink, send text records, then await `finish` to check the server's count. Drain both result streams before committing. Starting a stream successfully does not guarantee that its remaining rows will decode.

```rust
//! Finish a COPY sink, stream a query and drain COPY output.
mod common;
#[path = "common/items.rs"]
mod items;
use bytes::Bytes;
use futures_util::{SinkExt, TryStreamExt};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let db_pool = common::pool().await?;
    let mut conn = db_pool.get_conn().await?;
    items::setup(&conn).await?;

    let tx = db_pool.begin(&mut conn).await?;
    let query_handle = tx.as_conn();

    // Send two correctly escaped text records and await server confirmation.
    let copy_sink = query_handle.copy_in("COPY pg_temp.demo_items (id, label) FROM STDIN").await?;
    let mut copy_sink = std::pin::pin!(copy_sink);

    copy_sink.send(Bytes::from_static(b"2\tsecond\n3\tthird\n")).await?;
    let inserted_row_count = copy_sink.finish().await?;
    anyhow::ensure!(inserted_row_count == 2);

    let list_items_statement = query_handle.prepare_cached("SELECT id FROM pg_temp.demo_items ORDER BY id").await?;
    let item_row_stream = query_handle.query_raw(&list_items_statement, &[]).await?;
    let mut item_row_stream = std::pin::pin!(item_row_stream);

    let mut item_count = 0;
    while let Some(item_row) = item_row_stream.try_next().await? {
        item_count += 1;
        anyhow::ensure!(item_row.try_get::<_, i32>(0)? == item_count);
    }

    // Count bytes without collecting all chunks.
    let copy_output_stream = query_handle
        .copy_out("COPY (SELECT id, label FROM pg_temp.demo_items ORDER BY id) TO STDOUT")
        .await?;
    let mut copy_output_stream = std::pin::pin!(copy_output_stream);

    let mut exported_byte_count = 0;
    while let Some(copy_chunk) = copy_output_stream.try_next().await? {
        exported_byte_count += copy_chunk.len();
    }

    anyhow::ensure!(item_count == 3 && exported_byte_count > 0);

    tx.commit().await?;

    anyhow::ensure!(items::label(&conn, 3).await? == "third");
    eprintln!("Streamed {item_count} rows and exported {exported_byte_count} bytes");

    Ok(())
}
```

The example uses fixed COPY text records. Escape dynamic values according to the COPY format or use `tokio_postgres::binary_copy::BinaryCopyInWriter` with `COPY ... FROM STDIN BINARY`. For upserts, load a staging table and merge it in the same transaction.

## Read and write pools

[Read and write pools](examples/read_write_pools.rs) accepts optional `PGREADHOST` and `PGREADPORT` overrides. By default both pools point at the local writer, which demonstrates routing and transaction modes without simulating replica lag.

```rust
//! Route reads explicitly and borrow raw deadpool transactions through DbExecutor.
#[path = "common/config.rs"]
mod config;
use pg_pool::{DbExecutor, DbPools, DbPoolsConfig, ReadConsistency};

async fn read_only(db_executor: &dyn DbExecutor) -> anyhow::Result<bool> {
    let query_handle = db_executor.as_conn();
    let read_only_statement = query_handle.prepare_cached("SELECT current_setting('transaction_read_only')::boolean").await?;

    let transaction_mode_row = query_handle.query_one(&read_only_statement, &[]).await?;

    Ok(transaction_mode_row.try_get(0)?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let writer_config = config::config()?;
    let mut reader_config = writer_config.clone();

    // A single local server is enough to observe the transaction modes.
    if let Ok(reader_host) = std::env::var("PGREADHOST") {
        reader_config.host = reader_host;
    }

    if let Ok(reader_port) = std::env::var("PGREADPORT") {
        reader_config.port = reader_port.parse()?;
    }

    let db_pools = DbPools::new(
        &DbPoolsConfig {
            write: writer_config,
            read: reader_config,
        },
        "read_write_pools",
    )?;

    let mut writer_connection = db_pools.get_read_conn(ReadConsistency::Strong).await?;
    let tx = db_pools.begin_write(&mut writer_connection).await?;
    anyhow::ensure!(!read_only(&tx).await?);

    tx.commit().await?;

    let mut reader_connection = db_pools.get_read_conn(ReadConsistency::Eventual).await?;
    let tx = db_pools.begin_read(&mut reader_connection).await?;
    anyhow::ensure!(read_only(&tx).await?);

    tx.commit().await?;

    eprintln!("Strong used the writer, eventual opened a read-only transaction");

    Ok(())
}
```

- For writes use `get_write_conn` and `begin_write`.
- For read-after-write consistency, `get_read_conn(ReadConsistency::Strong)` chooses the writer. Use `begin_write` on that checkout for its timeout.
- For replica-tolerant reads use `get_read_conn(ReadConsistency::Eventual)` and `begin_read`. The replica may lag. The transaction is read-only even on the tutorial writer.

Both `begin_*` methods return the driver's `Transaction<'_>`. Pass `&tx` to the same `&dyn DbExecutor` methods. A method explicitly requiring the single-pool `DbTransaction` wrapper only accepts that wrapper. The caller must pair the checkout with the right begin method.

## Production configuration

### Timeouts, TLS and capacity

A service can deserialize [PostgresConfig](src/config/postgres_config.rs) from its configuration. Supply secrets through your deployment system. The example environment reader is separate from application configuration.

```yaml
postgres:
  host: localhost
  port: 5432
  dbname: orders
  user: orders
  password: "<injected by the application>"
  max_connections: 10
  acquire_timeout_ms: 2000
  connect_timeout_ms: 3000
  statement_timeout_ms: 5000
  # ssl_mode: require
  # ca_cert_path: /etc/ssl/pg-ca.pem
```

- Budget connections across all replicas and pools. Four application instances with two pools of ten can request up to 80 connections. Reserve capacity for other clients and maintenance.
- `acquire_timeout_ms` bounds pool acquisition. `connect_timeout_ms` covers connection setup. Both must be positive.
- Beginning a transaction sets `statement_timeout` locally via `set_config(..., true)`. It applies per SQL statement. Zero disables it. A transaction can span several statements, so give the overall operation its own deadline. Autocommit uses session or server settings.
- TLS defaults to `disable`. Both `prefer` and `require` need the `tls` feature and a CA path. Choose `require` when encryption is mandatory.
- PgBouncer transaction pooling pins a server session only during a transaction. Keep session-dependent operations inside a compatible transaction and enable protocol-level prepared statement support for cached statements. Use a direct or session-mode endpoint for migrations.

### Migrations and metrics

Enable `migrations` and depend on SQLx 0.9 with its `macros` and `migrate` features. Put SQL files under the calling package's `migrations/` directory. Run migrations against the writer before serving traffic.

```rust
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

async fn apply_migrations(config: &pg_pool::PostgresConfig) -> anyhow::Result<()> {
    pg_pool::run_migrations(config, &MIGRATOR, "orders-service").await
}
```

With `metrics` enabled, register the collector once per registry and prefix. For a `db_pool: Arc<DbPool>` and `metrics_registry: &prometheus::Registry` use the following call.

```rust
pg_pool::DbPoolCollector::register(metrics_registry, "orders", db_pool.clone())?;
```

Inspect `orders_db_pool_max_connections`, `orders_db_pool_connections`, `orders_db_pool_available_connections` and `orders_db_pool_waiting` by the `pool` label. For a local snapshot use `pool_status` or `write_pool_status` and `read_pool_status`. During shutdown stop scheduling new work, await tasks, release checkouts and call `close`. See the [PostgreSQL operations guide](../../documentation/postgres.md) for failover ownership.

## Common mistakes and troubleshooting

| Symptom | First check |
| --- | --- |
| `database pool is unavailable` | Inspect the underlying error. Compare waiting callers, available connections and checkout duration. |
| A worker waits while its parent holds a lock | Check for a second transaction waiting on a row locked by the parent. |
| An update is invisible | Confirm both operations use the same `&tx` or wait for commit and read from the writer. |
| Prepared statement errors | Prepare on the same connection and check PgBouncer compatibility. |
| Missing temporary table | Use the original checkout and connect directly to PostgreSQL. |
| TLS or CA error | Check the Cargo feature, SSL mode, CA mount and server name. |
| A spawned task outlives its caller | Retain and join its handle. Check the cancellation path. |

Inspect session state using the application name passed to the pool.

```sql
SELECT application_name, state, wait_event_type, wait_event
FROM pg_stat_activity
WHERE application_name = 'orders-service';
```

## Examples reference

Compile all examples without connecting to PostgreSQL with `cargo check -p pg-pool --examples --locked --features macros,transaction-context`. See [the six styles](#six-transaction-styles-in-four-examples) for the new examples. To run one, use the [local settings](#getting-started) and choose a command below.

| Source | What to observe | Run from the workspace root |
| --- | --- | --- |
| [basic_connection](examples/basic_connection.rs) | Database name and pool status | `cargo run -p pg-pool --example basic_connection` |
| [crud](examples/crud.rs) | Insert, query, update and delete | `cargo run -p pg-pool --example crud` |
| [repository](examples/repository.rs) | One repository, two execution modes | `cargo run -p pg-pool --example repository` |
| [transaction](examples/transaction.rs) | A committed label | `cargo run -p pg-pool --example transaction` |
| [rollback](examples/rollback.rs) | Explicit and automatic rollback | `cargo run -p pg-pool --example rollback` |
| [multiple_repositories](examples/multiple_repositories.rs) | Inventory and reservation commit together | `cargo run -p pg-pool --example multiple_repositories` |
| [row_locking](examples/row_locking.rs) | A worker skips a locked job | `cargo run -p pg-pool --example row_locking` |
| [transactional_outbox](examples/transactional_outbox.rs) | State and event share a commit | `cargo run -p pg-pool --example transactional_outbox` |
| [join](examples/join.rs) | Two completed reads | `cargo run -p pg-pool --example join` |
| [try_join_transaction](examples/try_join_transaction.rs) | Two labels in one transaction | `cargo run -p pg-pool --example try_join_transaction` |
| [spawn_repository](examples/spawn_repository.rs) | Move shared dependencies into a task | `cargo run -p pg-pool --example spawn_repository` |
| [spawn_transaction](examples/spawn_transaction.rs) | Open and commit inside a task | `cargo run -p pg-pool --example spawn_transaction` |
| [spawn_usecase](examples/spawn_usecase.rs) | Spawn a whole service method | `cargo run -p pg-pool --example spawn_usecase` |
| [spawn_multiple_connections](examples/spawn_multiple_connections.rs) | Two distinct PostgreSQL sessions | `cargo run -p pg-pool --example spawn_multiple_connections` |
| [batch_operations](examples/batch_operations.rs) | Ordered inserts and a bulk upsert | `cargo run -p pg-pool --example batch_operations` |
| [streaming_copy](examples/streaming_copy.rs) | COPY and row streams | `cargo run -p pg-pool --example streaming_copy` |
| [read_write_pools](examples/read_write_pools.rs) | Writer and read-only transaction modes | `cargo run -p pg-pool --example read_write_pools` |
