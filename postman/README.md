# Try Orders in Postman

Run a checkout, refund a payment and search for orders with 37 requests in five folders. The demo uses local Catalog and Billing mocks. No API key, card details or real payment is required. Each run creates new orders in your local database.

## Quick start

1. Start Docker. From the repository root, run `make docker-up-search` and wait for it to finish. You need Docker Compose and Make.
2. In Postman Desktop, click **Import** and select [orders-service.postman_collection.json](orders-service.postman_collection.json) and [docker.postman_environment.json](docker.postman_environment.json) together. Confirm the import.
3. Choose **Orders — Docker** in the environment selector. The collection also works with **No environment** on the default Docker port.
4. Open **Orders Microservice → 01. Health Checks → Readiness** and click **Send**. Expect HTTP 200.
5. Open **Orders Microservice → Run collection**. Keep the original order, all requests selected and one iteration. Start the run. The expected result is zero failed checks, including the deliberate HTTP errors in the last folder.

Stop the Docker stack with `make docker-down`. Volumes and demo orders are preserved.

## Choose a different launch mode

You can import all three JSON files together. Choose just one environment per run. Each environment supplies only `base_url`.

| Where Orders runs | Start from the repository root | Postman environment | Base URL |
| --- | --- | --- | --- |
| [Docker Compose](../documentation/docker_compose.md) | `make docker-up-search` | [Orders — Docker](docker.postman_environment.json) | `http://127.0.0.1:18080` |
| [IDE](../documentation/run_local.md) | `make docker-compose up`, then run `orders_service` in your IDE | [Orders — Local](local.postman_environment.json) | `http://127.0.0.1:8080` |
| Cargo | `make local-up-search` | Orders — Local | `http://127.0.0.1:8080` |
| [Minikube](../documentation/k8s_minikube.md) | `make k8s-up SEARCH=true`, then `make k8s-forward` in another terminal | Orders — Docker | `http://127.0.0.1:18080` |

If you started the basic stack without search, skip **04. Elasticsearch Search**. For custom ports, change only the selected environment's `base_url`. Use a local demo instance. The collection writes data.

## Walk through the requests manually

Each folder runs independently. Start with its first request and click **Send** on each request in order. The scripts generate a customer ID, save the server's order and operation IDs, and pass the cursor to the next page. Finish one folder before starting another because they share collection variables.

| Folder | What to look for |
| --- | --- |
| **01. Health Checks** | Both `/live` and `/ready` return 200. |
| **02. Order Checkout** | Create two MacBook Pros in one pickup order for USD 3453.84. Confirm it, pay, wait for the payment, then complete it. The customer history includes the completed order. |
| **03. Payment and Refund** | Pay for a fresh order. Once it is `paid`, cancel it and check the refund. The refund references the original payment and the order ends in `cancelled`. |
| **04. Elasticsearch Search** | Create two orders, wait for both to appear, then search by name, ID and filters. Compare the second cursor result with numbered page 2. |
| **05. Error Handling** | Identical valid requests produce distinct orders. A client-assigned ID or zero quantity returns 400, an unknown order returns 404, and repeated confirmation or payment returns 409. |

**Payment and refund.** HTTP 202 means the operation was accepted. When using **Send**, repeat **Check payment status** or **Check refund status** while the response says `pending`. Continue only after `succeeded`. Repeat the GET, not the payment or cancellation.

**Search.** With **Send**, repeat **Wait for indexing** until the response contains both orders. The search index updates asynchronously.

**Run collection** and **Run folder** repeat these reads automatically with a 500 ms pause and a limit of 60 attempts per wait. The number of HTTP requests can therefore exceed 37.

## Troubleshooting

| Symptom | Action |
| --- | --- |
| Connection refused | Check the selected environment and port. For Docker, run `make docker-ps`. For IDE development, start the Rust process after the dependencies. |
| Readiness fails | Wait for startup, then send **Readiness** again. Inspect `make docker-logs` for Docker or the IDE console for a host run. |
| Search returns 404 | Start with search enabled. For IDE runs, use `make docker-compose up`, remove any overrides that disable search and restart Orders. |
| Missing IDs or an unexpected 409 | Restart the folder from its first request. Avoid unrelated environments that override collection variables. |
| A wait reaches 60 attempts | Check Billing for a pending operation, or Kafka and Elasticsearch for missing search results. Retry the folder once the dependencies are ready. |

## Optional CLI run

From the repository root, run the same collection against Docker with local files.

```bash
postman collection run postman/orders-service.postman_collection.json \
  -e postman/docker.postman_environment.json --no-report-events
```

Append `-i "03. Payment and Refund"` to run only the refund folder. Omit `-e postman/docker.postman_environment.json` to use the collection's default URL.
