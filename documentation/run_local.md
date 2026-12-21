# Local development

[Import the Postman collection](../postman/README.md) and select **Orders — Local** for the IDE or Cargo on port 8080.

Run `make help` in the repository root to see all commands. Start Docker before using any of the workflows below.

## Run or debug from an IDE

1. Run `make docker-compose up` to start all dependencies, including Elasticsearch, Kibana and observability. Wait for the readiness message.
2. In your IDE, select the `orders_service` binary (`src/main.rs`) and use the repository root as the working directory. Start Run or Debug.
3. Open [Swagger UI](http://127.0.0.1:8080/swagger-ui/) or check [readiness](http://127.0.0.1:8080/ready).
4. Stop Orders in the IDE, then run `make docker-compose down` to stop the dependencies and keep their volumes.

Use `make ide-ps` to check container status and `make ide-logs` to follow logs.

The repository configuration enables Elasticsearch and OpenTelemetry. No IDE variables are required. Remove any old overrides that disable them. The command stops the Docker copy of Orders so only your IDE process consumes events.

## Run from a terminal

Run `make local-up` or `make local-up-search`. Both start the dependencies and run Orders through Cargo on port 8080. The search variant sets the environment variables automatically. Press Ctrl+C to stop Cargo, then run `make local-down`.

## Inspect the service

Run `make smoke` to exercise the order lifecycle and `make lint` to check formatting and Clippy. The service exposes `/live`, `/ready` and `/metrics`. During debugging, override settings with variables such as `APP__ORDERS__BILLING__TIMEOUT_MS=1000`.

[Compose and ports](docker_compose.md) · [Testing](testing.md)
