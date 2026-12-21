# Reading SQL results

[pg-pool](../README.md) · [Transaction options](transactions.md)

Import `pg_pool::DbExecutorExt` to run the same queries on `DbConnection`, `DbTransaction`, `DbSavepoint`, `&dyn DbExecutor` and the contextual executor. Each connection caches prepared statements. Bind values through `$1`, `$2` and subsequent parameters. Embedding values in the SQL would create a different cache entry for each variation.

## 1. Read a driver row

```sh
cargo run -p pg-pool --example query_native
```

The [native example](../examples/query_native.rs) reads the `id` column with `try_get` and checks that it equals 7.

```rust
let row = db.query_one("SELECT $1::integer AS id", &[&7_i32]).await?;

let id: i32 = row.try_get("id")?;
```

## 2. Validate a row in your own constructor

```sh
cargo run -p pg-pool --example query_typed
```

The [typed example](../examples/query_typed.rs) implements `TryFrom<&Row>` for `Item` and checks that the identifier is positive. `db.query_one_as::<Item>(sql, parameters).await?` calls that constructor. Conversion failures retain their cause in `DbError::Decode`. This approach lets you check domain rules when reading stored values.

## 3. Derive a mapping for a simple struct

```sh
cargo run -p pg-pool --example query_derive --features macros
```

The [derive example](../examples/query_derive.rs) reads one row with `item_id = 7` and `label = NULL`.

```rust
#[derive(pg_pool::PgRow)]
struct Item {
    #[pg(rename = "item_id")]
    id: i32,
    label: Option<String>,
}
```

The macro generates `TryFrom<&Row>` using column names. `Option` accepts a SQL NULL. A missing column is still an error. All three examples exit silently on success.

| Expected rows | Driver rows | Typed results |
| --- | --- | --- |
| Exactly one | `query_one` | `query_one_as::<T>` |
| Zero or one | `query_opt` | `query_opt_as::<T>` |
| Any number | `query` | `query_as::<T>` |

`query_scalar::<T>` reads the first column of exactly one row. `exists` expects one boolean, as in `SELECT EXISTS(SELECT 1 FROM stock WHERE item_id = $1)`.

`execute` returns the number of affected rows. Use `tx.execute_batch` to run one statement with multiple parameter sets. For explicit statement preparation, streaming reads and COPY, see the [low-level example](../examples/streaming_copy.rs).
