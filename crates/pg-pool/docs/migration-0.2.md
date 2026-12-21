# Upgrading to pg-pool 0.2

[pg-pool](../README.md) · [Compare six transaction styles](microservice.md)

You can upgrade one use case at a time. This release requires no database schema changes.

1. Existing calls to `pool.get_conn()`, `pool.begin(&mut conn)` and `db.as_conn()` still work. `DbTransaction::commit` and `rollback` now return `DbError`. Convert it to your application error and add a fallback arm to exhaustive matches on `DbError`.
2. Enable `with-uuid`, `with-chrono` and `with-json` for the driver types you use. The pool validates its configuration at construction time. `begin_write` explicitly requests a read-write transaction.
3. For new code, use `let mut conn = pool.acquire().await?` followed by `let tx = conn.begin().await?`. With separate endpoints, acquire from `pools.writer()` or `pools.reader()`. Use `begin_read_only()` on a replica. Read from the writer when you need to see a change immediately after commit.
4. Move simple operations to `in_transaction` individually. Keep manual control when you need to commit a result and then return an application error.
5. For [contextual transactions](transaction-context.md), share clones of one pool across the participating repositories. Convert all writes in a single atomic operation together. An explicit `&tx` is invisible to `pool.executor()`. Force the second write to fail and read back the first record to confirm that both changes rolled back.
