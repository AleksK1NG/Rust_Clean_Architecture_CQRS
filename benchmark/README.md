# One minute of mixed Orders traffic

Use an isolated local Compose project. The scripts use loopback port 18080 only. The seed and each run create real demo orders and persistent search documents. No payment endpoint is called.

From the repository root, with Docker, Python 3.9+ and k6 installed, run the following in one Bash session. Stop any previous stack using these ports first.

```bash
export COMPOSE_PROJECT=orders_load_demo
make docker-up-search
order_ids=$(mktemp)
python3 benchmark/seed.py > "$order_ids" &&
    k6 run --no-usage-report -e ORDER_IDS="$order_ids" -e PEAK_RPS=3000 benchmark/orders.js
```

Preparation is separate from the timed workload. The seed creates 10,000 store pickups for 500 fictional customers using available products from the demo catalog. It waits for the exact search count. On the same dedicated stack, wait for the index to catch up before resuming an interrupted seed. Existing store orders count toward the target. For a fresh measurement use a new Compose project name.

The four arrival-rate scenarios start together. One iteration sends one request. The peak must be a multiple of 10 between 100 and 3,000 RPS.

| Endpoint | Share | Target at peak |
| --- | ---: | ---: |
| GET by ID | 60% | 1,800/s |
| GET cursor search | 20% | 600/s |
| GET numbered search | 10% | 300/s |
| POST new order | 10% | 300/s |

The schedule holds 100 RPS for 5 seconds, reaches up to 1,000 in 5 seconds, ramps to the peak in 10 seconds, holds it for 35 seconds and ramps down for 5 seconds. There is no extra grace period. A cumulative HTTP failure rate of 5% or higher can abort the run after the first 10 seconds. Each scenario reserves workers for 60 ms per iteration at peak and can grow to 200 ms. Check dropped iterations before interpreting a rate shortfall.

Open [Orders Overview](http://127.0.0.1:13000/d/orders-overview/orders-overview), choose `app:8080` and the Compose project, then select the measured minute. Prometheus scrapes every five seconds. The panels use rolling 20-second rates. Allow the last scrape to arrive. Compare with the k6 client summary and the exact counts in PostgreSQL and Elasticsearch. The HTTP 201 only confirms the database commit.

Use `make docker-down` in the same shell to stop the stack. Volumes remain intact.
