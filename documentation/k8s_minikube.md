# Orders on minikube

Install Docker, minikube, kubectl and Helm. `make k8s-up` creates the `orders` profile, installs CloudNativePG, starts one PostgreSQL cluster with a primary and standby behind PgBouncer, builds the local images and installs the Helm chart. Set `MINIKUBE_CPUS`, `MINIKUBE_MEMORY` and `MINIKUBE_DISK` to adjust resources.

```bash
make k8s-up
make k8s-status
make k8s-smoke
```

Pass `SEARCH=true` to `k8s-up` and `k8s-smoke` to include Elasticsearch and Kibana. The extended smoke test temporarily forwards the billing port to exercise a lost provider response. `make k8s-lint` checks the chart without a cluster.

For manual access, run `make k8s-forward` in a separate terminal and leave it running while you use the addresses in [Infrastructure access](docker_compose.md#infrastructure-access).

Catalog and billing run as separate Deployments built from the same image. Catalog serves a static product list. Billing persists SQLite data on a volume. The application accesses both through internal Kubernetes Services. The release, namespace and minikube profile are separate from older demos. `make k8s-stop` stops the profile and preserves its data.

[PostgreSQL replication and failover](postgres.md) · [Testing](testing.md)

## Upgrading from a schema before migration 0003

Check the migration history before draining traffic. This procedure applies only if the database was created using the current [0001](../migrations/orders/0001_create_orders.sql) and [0002](../migrations/orders/0002_create_outbox.sql). Earlier demos changed the contents of `0001`. SQLx stops on a checksum mismatch even after all old writers have stopped. Use a fresh demo environment for those versions and retain the original data for a separate migration if needed.

The chart uses a rolling update. For this specific upgrade the old writers must stop before any new instance runs migrations. Schedule a maintenance window, stop automatic client retries of POST requests and suspend controllers that might recreate old writers.

1. Drain traffic and scale the old Orders Deployment to zero. Wait for all old pods to terminate. Stop any other writers using the same database.
2. Upgrade the release with the updated image and desired replica count. The service runs the [billing migration](../migrations/orders/0003_track_billing_order_version.sql) at startup. Verify that new pods use the intended image.
3. If migration fails, keep traffic closed and inspect the startup error. If `0003` reports unmatched pending operations, reconcile them with Billing. Do not restart the old writers against the migrated schema.
4. Confirm readiness and check that all pending operations have an order revision before restoring traffic and controllers. Final historical operations may have a null revision.

Fresh installations and compatible updates use the normal deployment procedure.
