# PostgreSQL and failover

Orders uses one connection pool for SQL reads and writes. PgBouncer routes that pool to the current primary. A standby receives WAL through asynchronous streaming replication and can take over when the primary fails.

| Connection | Docker Compose | Kubernetes |
| --- | --- | --- |
| Application | `pgbouncer:5432/orders` in transaction mode | `orders-pg-pooler-rw:5432/orders` in transaction mode |
| Migrations | `pgbouncer:5432/orders_migrations` in session mode | `orders-pg-rw:5432/orders` directly |
| Standby | `pg-node-2` at initialization | One standby managed by CloudNativePG |

Both Compose database names map to the same PostgreSQL database. The migration connection stays with one PostgreSQL session so SQLx can hold its advisory lock. Local runs use `127.0.0.1:16432` for both. Override connection settings under `db.connection` and `db.migrations` using [the service configuration](../config/config.yaml).

`/ready` returns `503` when Orders cannot reach writable PostgreSQL within its configured timeout. `/live` reports process health. In-flight requests can fail during the switch. Async replication can lose recently acknowledged writes if they have not reached the standby. If the result of a payment or refund is ambiguous, reconcile it with Billing before retrying.

## Exercise failover in Docker Compose

Start the stack and verify replication before promoting the standby. `make pg-status` shows node roles and streaming connections. Wait for any test order you intend to verify to reach the standby.

```bash
make docker-up
make smoke PORT=18080
make pg-status
make pg-failover
make smoke PORT=18080
```

The failover command stops PgBouncer and the former primary, promotes the standby, records the new writer and restarts PgBouncer on the same address. Orders reconnects through its existing pool. Restarting Orders also works with the same configuration.

`make pg-rejoin` replaces **the former primary's demo data volume** with a fresh base backup from the current primary. Run `make pg-status` afterward and confirm the standby is streaming before the next failover.

The state file is `.postgres-state/<compose-project>/writer` by default. Keep it alongside the demo volumes. If the command stops after recording a switch in progress, rerun `make pg-failover` to complete it. If a killed shell leaves a stale `lock` directory, remove that empty directory only after verifying that no failover or rejoin command is running. To install a fresh demo independently, use a new Compose project name so its writer state and volumes are separate.

If promotion succeeded but PgBouncer failed to start, check the current writer with `make pg-status` and recover the pooler with `docker compose up -d --wait --no-deps pgbouncer`. Rejoin the former primary before starting the entire stack again.

## Exercise failover in Kubernetes

CloudNativePG manages both instances of the `orders-pg` cluster. Its stable `orders-pg-rw` service follows the writer. PgBouncer and startup migrations use that service.

```bash
make k8s-up
make k8s-smoke
make k8s-pg-status
make k8s-failover
make k8s-pg-status
make k8s-smoke
```

The failover command deletes the current primary pod. Wait for the operator to report the promoted instance and a healthy cluster. After promotion, Orders continues through the same PgBouncer Service, and a fresh rollout can still apply migrations through `orders-pg-rw`.
