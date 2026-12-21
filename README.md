# Clean Architecture and CQRS in Rust: Building a REST API with Axum, PostgreSQL, Kafka and Elasticsearch

**Alexander Bryksin** · [GitHub](https://github.com/AleksK1NG) · [LinkedIn](https://www.linkedin.com/in/alexander-bryksin/)

[Run with Docker Compose](documentation/docker_compose.md) · [Follow an order in Swagger UI](#running-the-application) · [Import and run the Postman collection](postman/README.md) · [License and attribution](#license-and-attribution)

## Prerequisites

- **Docker Compose** — Install Docker with the Compose plugin and GNU Make. The Docker build includes Rust.
- **IDE or Cargo** — Also install Rust 1.99 or later with Cargo, a C/C++ toolchain and Perl to build the native dependencies. On Windows, use a Linux environment such as WSL2.
- **Smoke checks** — Install Bash, `curl`, `jq` and `uuidgen` on the host.

For the full walkthrough with search and observability, I suggest starting with 4 CPUs and 10 GiB of memory allocated to Docker Desktop. In one local run, the containers together used about 6.1 GiB after startup with a single order. Allow extra memory for builds and load tests. If resources are limited, `make docker-up` runs the checkout and payment flows without search or monitoring.

## Quick start

**Use a fresh database for this version.** If you ran an older demo, stop it and run `export COMPOSE_PROJECT=orders_checkout` before using Make. Choose an unused name and keep it for all commands in the same terminal. This preserves the old volumes and avoids a SQLx checksum mismatch for migration `0001`.

**Using an IDE?** Run `make docker-compose up`, then start `orders_service` from the repository root. Open [Swagger UI on port 8080](http://127.0.0.1:8080/swagger-ui/) or select **Orders — Local** in Postman. No environment variables are required.

Run `make help` from the repository root to see all commands. To run Orders inside Docker instead, use **`make docker-up-search`** with Docker Compose and Make.

| Workflow | Start | Orders port | Stop |
| --- | --- | --- | --- |
| [IDE with search and observability](documentation/run_local.md) | `make docker-compose up`, then run `orders_service` in your IDE | 8080 | Stop Orders, then `make docker-compose down` |
| Cargo | `make local-up` or `make local-up-search` | 8080 | Ctrl+C, then `make local-down` |
| Docker Compose | `make docker-up` | 18080 | `make docker-down` |
| Docker Compose with search and observability | `make docker-up-search` | 18080 | `make docker-down` |
| [Minikube](documentation/k8s_minikube.md) | `make k8s-up`, then `make k8s-forward` | 18080 | `make k8s-stop` |

Open Swagger UI on [port 8080](http://127.0.0.1:8080/swagger-ui/) or [port 18080](http://127.0.0.1:18080/swagger-ui/).

## Introduction

Hi everyone!

This turned out to be quite a long and detailed article. I wanted to take the time to walk you through the implementation, explain the decisions I made along the way and discuss some of the problems we had to solve. I hope you’ll find it both interesting and useful, and that some of these ideas will come in handy in your own projects.

In this article, I’d like to show you how I would implement an orders microservice in Rust using Clean Architecture and CQRS. We’ll build a REST API with Axum and Tokio, store orders in PostgreSQL and use Kafka to keep a search index in Elasticsearch up to date.

To give you an idea of how I’d design this service for production, let’s look at what can happen when a customer pays for an order.

Imagine you’re ordering two MacBooks for your team. You click **Pay** and a few seconds later your bank sends you a notification that your card has been charged. You refresh the order page. It still says “Payment pending.” Would you click **Pay** again?

Now let’s look at it from our side. Billing processed the payment, but our service never received the response. How do we find out whether the customer paid? What if our service restarts in the meantime? And how do we make sure we don’t charge the customer twice?

I find it much easier to understand the architecture of an application when I can follow one business scenario through the code. So let’s go back to the moment you placed that order. You can follow along in the [GitHub repository](https://github.com/AleksK1NG/Rust_Clean_Architecture_CQRS).

We’ll follow the HTTP request from the Axum controller to the use case. I’ll show you why I call Catalog before opening a database transaction, how the domain model calculates the total and how we save the order and its outbox event in the same PostgreSQL transaction. Then we’ll follow that event through Kafka and see how the order becomes searchable in Elasticsearch.

When we confirm the order, we’ll look at what happens if two requests try to change its status at the same time. Then we’ll come back to the **Pay** button, [make Billing drop a response](#what-happens-when-billing-loses-the-response) and watch the worker recover the payment.

Here is the architecture of the application.

<a href="assets/orders_architecture.svg"><img src="assets/orders_architecture.svg" alt="Orders HTTP and background processing with Catalog, Billing, PostgreSQL, Kafka and Elasticsearch." width="800"></a>

For simplicity I have the REST controllers, outbox publisher, Kafka consumers and billing worker in the same Rust application. We can run several instances. In the local environment Catalog and Billing are HTTP stubs. You can run the [complete example](#running-the-application) with Docker Compose.

### In this article

If you’re here for Clean Architecture, follow [the order creation flow](#creating-an-order) from the HTTP controller to PostgreSQL. If you’d like to run the example first, start with [the checkout requests](#running-the-application). For the Rust types, jump to [the domain model](#the-order-domain-model). For failure recovery, start with [the outbox](#transactional-outbox) or [payments and refunds](#payments-and-refunds).

- [Clean Architecture and CQRS](#clean-architecture-and-cqrs) and [project structure](#project-structure)
- [HTTP middleware](#http-request-processing) and [async context](#async-context-propagation)
- [Creating an order](#creating-an-order) and [calling Catalog](#http-clients)
- Confirming an order in the [HTTP controller](#confirming-an-order-the-http-controller) and the [use case](#confirming-an-order-the-use-case)
- [The order domain model](#the-order-domain-model), [newtypes and value objects](#newtypes-and-value-objects) and [ports and adapters](#ports-and-adapters)
- [PostgreSQL schema](#postgresql-schema), [persistence and transactions](#persisting-orders-in-postgresql) and [dependency injection](#wiring-everything-together)
- [Transactional Outbox](#transactional-outbox), [Kafka publisher](#domain-events-and-kafka) and [the Elasticsearch read model](#cqrs-and-elasticsearch)
- [Payments and refunds](#payments-and-refunds) and [what happens if the customer clicks Pay again](#what-happens-if-the-customer-clicks-pay-again)
- [Tracing and monitoring](#observability), [application lifecycle](#application-lifecycle) and [deployment](#docker-and-kubernetes)
- [Testing](#testing) and [running the application](#running-the-application)
- [Do we need all of this for every microservice?](#do-we-need-all-of-this-for-every-microservice)
- [Appendix: My PostgreSQL and async context libraries](#appendix-my-postgresql-and-async-context-libraries)

## Technology stack

The main dependencies I used in this project are the following.

| Dependency | Where I use it |
| --- | --- |
| Tokio, Axum and Tower | HTTP server, middleware and background tasks |
| Serde and Utoipa | Request and response DTOs, serialization and OpenAPI |
| reqwest | Catalog and Billing clients |
| deadpool-postgres and tokio-postgres | Connection pool, transactions and queries |
| SQLx | Database migrations |
| rdkafka | Kafka producer and consumers |
| Elasticsearch | Indexing commercial snapshots and searching titles, descriptions and models |
| tracing, OpenTelemetry and Prometheus | Distributed tracing, logging and metrics |
| Testcontainers | Integration tests with PostgreSQL, Kafka and Elasticsearch |

The [workspace manifest](Cargo.toml) lists the dependencies. You’ll see two PostgreSQL libraries there. I use `tokio-postgres` to execute application queries and the SQLx migration runner to apply schema changes.

## Clean Architecture and CQRS

Let’s start with a small example. Our REST controller calls the `handle` method of `CreateOrderCommandHandler`. The handler calls `lookup_products` on a `CatalogClient` and `insert_order` on an `OrdersRepository`. If you open the handler you won’t find any URLs, HTTP status codes or SQL there. Where are the implementations of these methods?

In Rust I use traits for the interfaces. In this example I keep them in `orders/ports`. I implement `CatalogClient` for `CatalogHttpClient` and `OrdersRepository` for `OrdersPgRepository`. In `app/dependencies.rs` I create the instances and pass them to the handler. For confirmation we use the same repository and don’t need the Catalog client.

The **Dependency Rule** is easiest to see in the repository. At runtime the command handler calls the PostgreSQL adapter. In the source code both depend on a trait defined by Orders. That trait describes the operations the application needs. The concrete adapter supplies the SQL.

<a href="assets/orders-article-dependencies.svg"><img src="assets/orders-article-dependencies.svg" alt="Source dependencies for confirmation. Both the command handler and the PostgreSQL adapter depend on the Orders repository trait. The handler and adapter share one database pool." width="800"></a>

The application layer depends on `DbPool` from our [`pg-pool` crate](crates/pg-pool). A command controls the transaction lifetime, and the PostgreSQL adapter looks up the current session when it executes SQL. The domain and the repository signatures stay independent of the database driver. Moving to a store with different transaction semantics would still affect the use cases.

When I’m deciding where a piece of code belongs, I usually ask myself what would make me change it. Suppose the store decides to stop accepting cancellations once an order has been paid for. Where would you change that rule? Would you open the same file if all you wanted to change was the JSON response?

| What changes? | Where I’d start |
| --- | --- |
| Which orders a customer can cancel | The domain, in `OrderStatus::cancel` |
| Which changes have to commit together when we request a refund | The use case, in `CancelOrderCommandHandler` |
| How we represent the refund in JSON | The HTTP response types |
| How we lock the order while processing the cancellation | The PostgreSQL repository |
| How we submit the refund to Billing | The Billing HTTP client |
| Which implementation of `BillingClient` we pass to the reconciler | The application bootstrap |

If we switched from Axum to another HTTP framework or replaced Elasticsearch, I’d expect the same domain tests for cancellation to pass without any changes.

I use **Command Query Responsibility Segregation (CQRS)** to separate two kinds of work. A command asks the service to change something. A query asks for information. The confirmation command must make its decision against a locked order. Reading the same order for the details page needs a simple lookup.

Both paths start with the same PostgreSQL table. Later we’ll build a separate read model for product search. Keeping these two decisions separate lets me use command and query handlers in a small service without taking on the cost of a search cluster.

## Project structure

Here is the structure of the [src directory](src). I included the files we’ll use in the examples and omitted most of the module declarations and constants.

```text
src/                                            # Orders service
├── main.rs                                     # Load config, start tracing and run App
├── lib.rs                                      # Export service modules
├── config.rs                                   # Read YAML and environment overrides
├── app/                                        # Application bootstrap
│   ├── mod.rs                                  # Start the server and background tasks
│   ├── dependencies.rs                         # Build clients, repositories and handlers
│   ├── http.rs                                 # Build the router and middleware stack
│   ├── http_server.rs                          # Serve HTTP and drain connections
│   └── shutdown.rs                             # Stop workers and flush Kafka
├── infra/                                      # Shared transport code
│   ├── middleware.rs                           # Request context, access logs and timings
│   ├── http_errors.rs                          # Format HTTP error responses
│   ├── metrics.rs                              # Expose the Prometheus registry
│   ├── observability.rs                        # Inject and extract trace context
│   └── kafka/                                  # Shared Kafka operations
│       ├── topics.rs                           # Create configured topics
│       ├── producer.rs                         # Create and flush the producer
│       ├── consumer.rs                         # Create the consumer and commit offsets
│       ├── headers.rs                          # Read record headers and trace fields
│       └── retry.rs                            # Forward records and retry delivery
├── orders/                                     # Order processing
│   ├── settings.rs                             # Client timeouts, worker intervals and limits
│   ├── api/                                    # Incoming requests and records
│   │   ├── http/                               # Axum adapter
│   │   │   ├── routes.rs                       # Bind each route to its handler
│   │   │   ├── controller/                     # Axum handlers
│   │   │   │   ├── commands.rs                 # Create, confirm, pay, cancel and complete
│   │   │   │   └── queries.rs                  # Read orders, operations and search results
│   │   │   ├── dto/                            # Public HTTP models
│   │   │   │   ├── requests.rs                 # Convert requests to commands and queries
│   │   │   │   └── responses.rs                # Build response DTOs and operation links
│   │   │   ├── money.rs                        # Convert USD strings to and from cents
│   │   │   ├── errors.rs                       # Map OrdersError to HTTP status codes
│   │   │   └── openapi.rs                      # Register API paths and schemas
│   │   └── kafka/                              # Search index consumer
│   │       ├── consumer.rs                     # Index, retry or forward to the DLQ
│   │       └── order_event.rs                  # Check headers and decode the order snapshot
│   ├── usecase/                                # Application logic
│   │   ├── commands/                           # Each command and its handle method
│   │   │   ├── mod.rs                          # Export commands, results and handlers
│   │   │   ├── create_order.rs                 # CreateOrderCommand and Catalog lookup
│   │   │   ├── confirm_order.rs                # ConfirmOrderCommand and status update
│   │   │   ├── pay_order.rs                    # PayOrderCommand and payment scheduling
│   │   │   ├── cancel_order.rs                 # CancelOrderCommand and refund request
│   │   │   └── complete_order.rs               # CompleteOrderCommand and final update
│   │   ├── queries/                            # Query types and their handlers
│   │   │   ├── get_order.rs                    # Load the current order by ID
│   │   │   ├── list_customer_orders.rs         # Page through a customer’s orders
│   │   │   ├── get_billing_operation.rs        # Look up an operation for one order
│   │   │   └── search_orders.rs                # Validate search filters and query the index
│   │   ├── events/                             # Outgoing event construction
│   │   │   └── order_outbox_event.rs           # Serialize an order into NewOutboxEvent
│   │   ├── billing/                            # Reconcile pending operations
│   │   │   └── reconcile_billing_operation.rs  # Claim, call Billing, reschedule or settle
│   │   └── errors.rs                           # Application errors and dependency failures
│   ├── domain/                                 # Types used by the application
│   │   ├── order.rs                            # Order aggregate and snapshot validation
│   │   ├── checkout.rs                         # Calculate totals and check milestones
│   │   ├── values.rs                           # Validate money, quantities and other values
│   │   ├── order_item.rs                       # Create a line from a catalog offer
│   │   ├── order_status.rs                     # Allowed transitions and billing outcomes
│   │   ├── billing_operation.rs                # Payment and refund records
│   │   ├── events.rs                           # Event names and expected order states
│   │   ├── identifiers.rs                      # Typed order, product and operation IDs
│   │   ├── order_search_projection.rs          # Map a snapshot to search fields
│   │   └── errors.rs                           # Domain rule violations
│   ├── ports/                                  # Traits used by handlers
│   │   ├── orders_repository.rs                # Read, lock and persist orders
│   │   ├── billing_repository.rs               # Store, claim and finish operations
│   │   ├── search_repository.rs                # Index snapshots and query projections
│   │   ├── catalog_client.rs                   # Look up products by ID
│   │   └── billing_client.rs                   # Check and submit billing operations
│   ├── client/                                 # Outgoing HTTP adapters
│   │   ├── catalog_client.rs                   # POST product IDs and validate offers
│   │   └── billing_client.rs                   # GET and PUT by operation ID
│   ├── repository/                             # Storage adapters
│   │   ├── postgres/                           # PostgreSQL implementations
│   │   │   ├── orders_repository.rs            # Run order reads, inserts and updates
│   │   │   ├── billing_repository.rs           # Execute billing and worker claim queries
│   │   │   ├── queries.rs                      # SQL for both repositories
│   │   │   └── mappers.rs                      # Convert database rows to domain objects
│   │   └── elasticsearch/                      # Search implementation
│   │       └── orders_repository.rs            # Create the index, write and query documents
│   └── worker/                                 # Background billing task
│       └── billing_worker.rs                   # Run reconciliation and count outcomes
└── outbox/                                     # Transactional event delivery
    ├── models.rs                               # New and stored event types
    ├── repository_traits.rs                    # Event storage contract
    ├── publisher_traits.rs                     # Batch publication contract
    ├── repository/                             # PostgreSQL outbox adapter
    │   ├── outbox_pg_repository.rs             # Insert, lock, mark and clean up events
    │   ├── queries.rs                          # Outbox SQL and column names
    │   └── mappers.rs                          # Decode event rows
    ├── relay.rs                                # Poll, publish and mark delivered batches
    └── publisher/                              # Kafka adapter
        └── kafka_outbox_publisher.rs           # Set headers and wait for delivery reports
```

When I follow an HTTP request, I start at [routes.rs](src/orders/api/http/routes.rs). The functions in [controller](src/orders/api/http/controller) extract request data and call the application. The types in [dto](src/orders/api/http/dto) define the JSON the client sees. To find the transaction or a business decision, follow the call into `usecase`.

For example, there are three files related to Catalog. In `usecase/commands/create_order.rs` we call the method, in `ports/catalog_client.rs` we declare the trait and in `client/catalog_client.rs` we implement the HTTP call. I use the same structure for repositories.

## HTTP request processing

Here is the sequence of calls for `POST /api/v1/orders` up to the point where we have the product prices. The arrows show the calls in the application. We’ll compare this diagram with the actual [Jaeger trace](#observability).

<a href="assets/orders-article-http.svg"><img src="assets/orders-article-http.svg" alt="Axum middleware, the create_order controller, command handler and Catalog client in execution order." width="800"></a>

In [build_router](src/app/http.rs) I register the routes and apply the following middleware to the router.

```rust
fn apply_http_middleware(router: Router, http_metrics: Arc<HttpMetrics>, http_config: HttpConfig, requests_cancellation_token: CancellationToken) -> Router {
    let request_timeout = http_config.request_timeout();
    let async_context_settings = AsyncContextSettings {
        request_timeout,
        requests_cancel: requests_cancellation_token,
    };

    let log_ignore_paths: Arc<[String]> = http_config.log_ignore_paths.into();

    router.layer(
        ServiceBuilder::new()
            .layer(middleware::from_fn(tracing_middleware))
            .layer(middleware::from_fn(error_envelope_middleware))
            .layer(middleware::from_fn_with_state(log_ignore_paths, request_logger_middleware))
            .layer(middleware::from_fn_with_state(http_metrics, http_metrics_middleware))
            .layer(middleware::from_fn_with_state(async_context_settings, async_context_middleware))
            .layer(CatchPanicLayer::custom(panic_response))
            .layer(TimeoutLayer::with_status_code(
                StatusCode::GATEWAY_TIMEOUT,
                request_timeout + TIMEOUT_LAYER_MARGIN,
            )),
    )
}
```

The tracing middleware creates a span for the matched route. The error middleware formats error responses. The logger and metrics middleware receive the final status, including a timeout returned by the async context middleware. The last two layers catch panics and limit how long the inner service can run.

Here is how I pass the command and query handlers to Axum in [orders_routes](src/orders/api/http/routes.rs). Pay attention to `with_state`. Each controller receives its own handler.

```rust
pub fn orders_routes(order_handlers: OrderHandlers, search_orders_query_handler: Option<Arc<SearchOrdersQueryHandler>>) -> Router {
    let orders_router = Router::new()
        .route(
            ORDERS_PATH,
            post(commands::create_order).with_state(order_handlers.create_order_command_handler),
        )
        .route(
            CONFIRM_ORDER_PATH,
            post(commands::confirm_order).with_state(order_handlers.confirm_order_command_handler),
        )
        .route(PAY_ORDER_PATH, post(commands::pay_order).with_state(order_handlers.pay_order_command_handler))
        .route(
            CANCEL_ORDER_PATH,
            post(commands::cancel_order).with_state(order_handlers.cancel_order_command_handler),
        )
        .route(
            COMPLETE_ORDER_PATH,
            post(commands::complete_order).with_state(order_handlers.complete_order_command_handler),
        )
        .route(
            ORDERS_PATH,
            get(queries::list_customer_orders).with_state(order_handlers.list_customer_orders_query_handler),
        )
        .route(ORDER_PATH, get(queries::get_order).with_state(order_handlers.get_order_query_handler))
        .route(
            BILLING_OPERATION_PATH,
            get(queries::get_billing_operation).with_state(order_handlers.get_billing_operation_query_handler),
        );

    match search_orders_query_handler {
        Some(search_orders_query_handler) => orders_router
            .route(
                ORDERS_SEARCH_PAGE_PATH,
                get(queries::search_orders_page).with_state(search_orders_query_handler.clone()),
            )
            .route(ORDERS_SEARCH_PATH, get(queries::search_orders).with_state(search_orders_query_handler)),
        None => orders_router.route(ORDERS_SEARCH_PATH, get(queries::search_disabled)),
    }
}
```

For example, `post(commands::create_order)` receives the same `Arc<CreateOrderCommandHandler>` we create in [OrderServices::new](#wiring-everything-together). Axum extracts the state and deserializes the request body before calling our controller.

## Async context propagation

In the [async context middleware](src/infra/middleware.rs) I set a ten-second deadline for the whole request. If the call to Catalog takes half a second, we have at most nine and a half seconds left to save the order and return the response.

Here’s the part that passes the context to the next service, with tracing and shutdown handling omitted.

```rust
let request_id = parse_request_id(http_request.headers()).unwrap_or_else(Uuid::new_v4);

let async_context = AsyncContext::from_request_id(request_id).with_timeout(async_context_settings.request_timeout);
let _cancel_on_drop = async_context.cancellation().drop_guard();

http_request.extensions_mut().insert(async_context.clone());

let handle_request = next_service.run(http_request);
let request_result = async_context.run_with_timeout(handle_request).await;
```

I store a copy of the context in the request extensions. [`run_with_timeout`](crates/tokio-async-context/src/execution.rs) makes the same context available throughout the call without passing it to every method. If the deadline expires, the middleware returns a `504`. The logger and metrics middleware see that status too. You can find the [full middleware implementation](#request-context-and-middleware-implementation) in the appendix.

One important detail here is that cancellation drops the future. If PostgreSQL has already committed the transaction, cancelling the HTTP request can’t undo this commit. I use the database to store work which has to continue after the request finishes, for example publishing events and processing payments.

## Creating an order

For example, let’s create an order for two MacBook Pros and choose pickup. In [`commands::create_order`](src/orders/api/http/controller/commands.rs) we receive the customer ID, channel, fulfillment method, recipient and selected quantities. Courier checkout also requires a destination. The handler combines the [orders route](src/orders/api/http/routes.rs) with the ID returned by the use case to build the resource URL. Both the router and the response builder use [`ORDERS_PATH`](src/orders/api/http/constants.rs).

```rust
/// Create an order.
///
/// The service assigns a new UUID v7 and records current catalog prices on every successful request.
#[utoipa::path(
    post, path = "/api/v1/orders",
    request_body = CreateOrderRequest,
    responses(
        (status = 201, description = "Order created.", body = Order,
            headers(("Location" = String, description = "Relative URL of the created order."))),
        (status = 400, description = "Invalid customer, delivery details or line items.", body = ErrorResponse),
        (status = 422, description = "A requested product is unavailable.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "Catalog is unavailable or the service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.create_order", skip_all)]
pub(in crate::orders::api::http) async fn create_order(
    State(create_order_command_handler): State<Arc<CreateOrderCommandHandler>>,
    ApiJson(create_order_request_dto): ApiJson<CreateOrderRequest>,
) -> Result<impl IntoResponse, OrdersError> {
    let order_aggregate = create_order_command_handler.handle(create_order_request_dto.try_into()?).await?;

    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, format!("{ORDERS_PATH}/{}", order_aggregate.id()))],
        Json(Order::from(order_aggregate)),
    ))
}
```

The request body belongs to the HTTP adapter. Here is how [`CreateOrderCommand::try_from`](src/orders/api/http/dto/requests.rs) builds the command we pass to the application.

```rust
impl TryFrom<CreateOrderRequest> for usecase::CreateOrderCommand {
    type Error = OrdersError;

    fn try_from(create_order_request_dto: CreateOrderRequest) -> Result<Self, Self::Error> {
        let requested_products = create_order_request_dto
            .items
            .into_iter()
            .map(|requested_product_dto| {
                Ok(usecase::RequestedProduct {
                    product_id: requested_product_dto.product_id.into(),
                    quantity: requested_product_dto
                        .quantity
                        .try_into()
                        .map_err(|_| OrdersError::Invalid(usecase::INVALID_ORDER_QUANTITY_OR_DUPLICATE_PRODUCT))?,
                })
            })
            .collect::<Result<Vec<_>, OrdersError>>()?;

        Ok(Self {
            customer_id: create_order_request_dto.customer_id.into(),
            sales_channel: create_order_request_dto.sales_channel.into(),
            fulfillment_method: create_order_request_dto.fulfillment_method.into(),
            delivery: crate::orders::domain::DeliveryDetails {
                recipient: create_order_request_dto.recipient.try_into()?,
                delivery_address: create_order_request_dto.delivery_address.map(TryInto::try_into).transpose()?,
            },
            items: requested_products,
        })
    }
}
```

### Calling the use case

In [`CreateOrderCommandHandler::handle`](src/orders/usecase/commands/create_order.rs), notice where we first borrow a database connection.

```rust
/// Validates the request and resolves catalog prices before storing the order and its creation event atomically.
#[tracing::instrument(name = "OrdersUseCase.create_order", skip_all, fields(customer_id = %create_order_command.customer_id))]
#[transaction_context]
pub async fn handle(&self, mut create_order_command: CreateOrderCommand) -> Result<Order, OrdersError> {
    create_order_command.validate_and_normalize(self.max_items.get(), self.max_quantity.get())?;

    let product_ids: Vec<_> = create_order_command.items.iter().map(|requested_product| requested_product.product_id).collect();

    let catalog_products = self.catalog_client.lookup_products(&product_ids).await?;

    let terms = CheckoutTerms {
        sales_channel: create_order_command.sales_channel,
        fulfillment_method: create_order_command.fulfillment_method,
        tax_rate_bps: self.tax_rate_bps,
        shipping: match create_order_command.fulfillment_method {
            FulfillmentMethod::Pickup => Money::ZERO,
            FulfillmentMethod::Courier => self.courier_shipping,
        },
    };

    let order = create_order_command.build_order(catalog_products, terms)?;

    let tx = self.db_pool.start_transaction().await?;

    self.orders_repository.insert_order(&order, &create_order_command.delivery).await?;

    self.outbox_repository.create_outbox_event(&OrderOutboxEvent::created(&order)?).await?;

    tx.commit().await?;

    Ok(order)
}
```

The attribute sets up an empty scope. Validation, Catalog and the aggregate constructor can all fail before `start_transaction()` takes a connection. Both repositories resolve the same transaction. The first saves the order and delivery details, and the second saves the event. We wait for commit before returning the order.

<a href="assets/orders-article-transaction.svg"><img src="assets/orders-article-transaction.svg" alt="The handler saves the order, delivery details and outbox event in one transaction before returning the order." width="800"></a>

Now let’s go through the methods in the same order as we call them in `handle`.

First, [`validate_and_normalize`](src/orders/usecase/commands/create_order.rs) checks the request and orders the product IDs. I keep the [validation messages](src/orders/usecase/commands/constants.rs) next to the commands so the client gets the same explanation wherever a command is submitted.

```rust
pub fn validate_and_normalize(&mut self, max_items: usize, max_quantity: u32) -> Result<(), OrdersError> {
    // Require a non-nil customer ID and between one and max_items order lines.
    if self.customer_id.as_uuid().is_nil() || self.items.is_empty() || self.items.len() > max_items {
        return Err(OrdersError::Invalid(INVALID_CUSTOMER_OR_ITEM_COUNT));
    }

    if !self.delivery.valid_for(self.fulfillment_method) {
        return Err(OrdersError::Invalid(INVALID_RECIPIENT_OR_ADDRESS));
    }

    // Sorting makes duplicate products adjacent.
    self.items.sort_unstable_by_key(|requested_product| requested_product.product_id);

    // Each line needs a non-nil product ID and a quantity between one and max_quantity.
    let has_invalid_item = self
        .items
        .iter()
        .any(|requested_product| requested_product.product_id.as_uuid().is_nil() || requested_product.quantity.units() > max_quantity);

    // A product may appear only once, even when its requested quantities differ.
    let has_duplicate_product = self.items.windows(2).any(|adjacent_products| adjacent_products[0].product_id == adjacent_products[1].product_id);

    // Reject the entire order if any line is invalid or a product appears twice.
    if has_invalid_item || has_duplicate_product {
        return Err(OrdersError::Invalid(INVALID_ORDER_QUANTITY_OR_DUPLICATE_PRODUCT));
    }

    Ok(())
}
```

### HTTP clients

For the Catalog client I use the following [trait](src/orders/ports/catalog_client.rs).

```rust
/// Looks up current prices and availability for a batch of products.
#[async_trait]
pub trait CatalogClient: Send + Sync {
    async fn lookup_products(&self, product_ids: &[ProductId]) -> Result<Vec<CatalogProduct>, OrdersError>;
}
```

For two MacBooks we send one product ID to Catalog. We already have the quantity in the command. Here is the [`CatalogHttpClient::lookup_products`](src/orders/client/catalog_client.rs) method.

```rust
#[tracing::instrument(name = "CatalogClient.lookup_products", skip_all, fields(product_count = product_ids.len()))]
async fn lookup_products(&self, product_ids: &[ProductId]) -> Result<Vec<CatalogProduct>, OrdersError> {
    let catalog_http_response = self
        .http_client
        .post(self.lookup_url.clone())
        .json(&ProductsLookup { product_ids })
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| OrdersError::dependency(CATALOG_SERVICE, error))?;

    let offers: Vec<CatalogOfferDto> = catalog_http_response.json().await.map_err(|error| OrdersError::dependency(CATALOG_SERVICE, error))?;

    validate_catalog_products(&offers)?;

    offers
        .into_iter()
        .filter(|offer| product_ids.contains(&offer.id))
        .map(|offer| CatalogProduct::try_from(offer).map_err(|_| OrdersError::Domain(OrderError::ProductUnavailable)))
        .collect()
}
```

What if the response contains the same ID twice, once at $1,599 and once at $1,699? If we collect those entries into a map straight away, the total could depend on their order in the response. Here’s the check we run first.

```rust
/// Reject ambiguous offers before matching catalog prices to order lines.
fn validate_catalog_products(products: &[CatalogOfferDto]) -> Result<(), OrdersError> {
    let mut product_ids = std::collections::HashSet::with_capacity(products.len());

    for product in products {
        if !product_ids.insert(product.id) {
            return Err(OrdersError::dependency(CATALOG_SERVICE, anyhow::anyhow!("duplicate product {}", product.id)));
        }
    }

    Ok(())
}
```

I check the IDs before collecting products into a map. After that check, the adapter converts the requested offers from `CatalogOfferDto` to `CatalogProduct`. A negative price or a blank SKU makes the product unavailable. If Catalog returns an error or sends two entries for the same product, we return an error to the controller. At this point we haven’t acquired a database connection.

### Mapping the response to the aggregate

Once we have the catalog response, [`build_order`](src/orders/usecase/commands/create_order.rs) matches the requested quantities to the products and calls the aggregate factory.

```rust
fn build_order(&self, catalog_products: Vec<CatalogProduct>, terms: CheckoutTerms) -> Result<Order, OrderError> {
    let mut catalog_products_by_id: HashMap<_, _> = catalog_products.into_iter().map(|catalog_product| (catalog_product.id, catalog_product)).collect();
    let mut order_items = Vec::with_capacity(self.items.len());

    for requested_product in &self.items {
        let catalog_product = catalog_products_by_id.remove(&requested_product.product_id).ok_or(OrderError::ProductUnavailable)?;

        order_items.push(OrderItem::from_catalog_product(
            catalog_product,
            requested_product.quantity,
            terms.tax_rate_bps,
        )?);
    }

    Order::create(self.customer_id, order_items, terms)
}
```

For the same example we now have one order item with quantity 2 and a unit price of 159,900 cents. The repository receives the aggregate with the calculated total and the product details. We don’t need to call Catalog when reading the order.

Each successful creation gets a new UUID v7. Two POST requests with the same body create two orders. The outbox guarantees we store the event with the order. It doesn’t deduplicate incoming HTTP requests.

## Confirming an order: the HTTP controller

Now we have the order ID from the `Location` header. Let’s see what changes when the controller needs to update an existing order. To confirm it the client sends a POST request to `/api/v1/orders/{order_id}/confirm` with an empty body.

Here is [`commands::confirm_order`](src/orders/api/http/controller/commands.rs) in our Axum controller. The OpenAPI description lists the responses, and the signature tells us which type the handler returns on success.

```rust
/// Confirm an order.
///
/// Move an order from `created` to `confirmed` so it can be paid. Send an empty body.
#[utoipa::path(
    post, path = "/api/v1/orders/{order_id}/confirm",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order to confirm."),
    ),
    responses(
        (status = 200, description = "Order confirmed.", body = Order),
        (status = 400, description = "Invalid order ID or a non-empty request body.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 409, description = "Only orders in the created state can be confirmed.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.confirm_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn confirm_order(
    State(confirm_order_command_handler): State<Arc<ConfirmOrderCommandHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
    _: EmptyBody,
) -> Result<Json<Order>, OrdersError> {
    let order_aggregate = confirm_order_command_handler.handle(ConfirmOrderCommand { order_id: order_id.into() }).await?;

    Ok(Json(order_aggregate.into()))
}
```

The last line of the handler converts the aggregate into the HTTP response model. Calling `into()` invokes [`Order::from`](src/orders/api/http/dto/responses.rs).

```rust
impl From<domain::Order> for Order {
    fn from(order_aggregate: domain::Order) -> Self {
        let order_snapshot = order_aggregate.into_snapshot();

        Self {
            id: order_snapshot.id.as_uuid(),
            order_number: order_snapshot.checkout.order_number.into_string(),
            sales_channel: order_snapshot.checkout.sales_channel.into(),
            fulfillment_method: order_snapshot.checkout.fulfillment_method.into(),
            tax_rate_bps: order_snapshot.checkout.tax_rate_bps.basis_points(),
            shipping: money::dollars(order_snapshot.checkout.shipping),
            items_count: order_snapshot.checkout.items_count,
            total_quantity: order_snapshot.checkout.total_quantity.units(),
            subtotal: money::dollars(order_snapshot.checkout.subtotal),
            discount: money::dollars(order_snapshot.checkout.discount),
            tax: money::dollars(order_snapshot.checkout.tax),
            confirmed_at: order_snapshot.milestones.confirmed_at,
            paid_at: order_snapshot.milestones.paid_at,
            cancelled_at: order_snapshot.milestones.cancelled_at,
            refunded_at: order_snapshot.milestones.refunded_at,
            completed_at: order_snapshot.milestones.completed_at,

            customer_id: order_snapshot.customer_id.as_uuid(),
            status: order_snapshot.status.into(),
            version: order_snapshot.version.revision(),
            currency: order_snapshot.currency.into_string(),
            total: money::dollars(order_snapshot.total),
            items: order_snapshot.items.into_iter().map(Into::into).collect(),
            created_at: order_snapshot.created_at,
            updated_at: order_snapshot.updated_at,
        }
    }
}
```

There are two types called `Order` in this flow. The use case returns our aggregate. The `Order` in `Json<Order>` is the HTTP response model imported from [dto::responses](src/orders/api/http/dto/responses.rs).

The transaction has already finished by the time we build the response. The controller gets the command handler from `State`, the ID from the path and an empty body from our extractor. Sending `{}` fails the empty body check.

I let the handler validate the request format and translate the result. The application loads the order under a lock, and the domain checks the transition. Here is what a client sees.

| Request | HTTP response |
| --- | --- |
| Invalid UUID or a nonempty body | `400 Bad Request` |
| A valid ID for an order which doesn’t exist | `404 Not Found` |
| Another request has already confirmed this order | `409 Conflict` |
| Confirmation succeeded | `200 OK` with the updated order |

The `?` operator lets us propagate an error from the use case. You can follow the conversion into HTTP responses in the [HTTP adapter](src/orders/api/http/errors.rs) and the [common error handling code](src/infra/http_errors.rs). The domain only has to tell us that a transition is invalid. The HTTP status code belongs here.

I keep the Utoipa descriptions next to each endpoint. In particular, I document the response body and the `Location` header for asynchronous commands. A client needs to know whether it has received the final state or a URL to check later.

## Confirming an order: the use case

Let’s follow the call into [`ConfirmOrderCommandHandler::handle`](src/orders/usecase/commands/confirm_order.rs). What has to happen before we can return the updated order?

```rust
/// Locks the order and records confirmation and its event in one transaction.
#[tracing::instrument(name = "OrdersUseCase.confirm_order", skip_all, fields(order_id = %confirm_order_command.order_id))]
#[transaction_context]
pub async fn handle(&self, confirm_order_command: ConfirmOrderCommand) -> Result<Order, OrdersError> {
    let tx = self.db_pool.start_transaction().await?;

    let Some(mut order) = self.orders_repository.get_order_by_id_for_update(confirm_order_command.order_id).await? else {
        tx.rollback().await?;

        return Err(OrdersError::NotFound);
    };

    if let Err(error) = order.confirm() {
        tx.rollback().await?;

        return Err(error.into());
    }

    self.orders_repository.update_order_status_by_id(&order).await?;

    self.outbox_repository.create_outbox_event(&OrderOutboxEvent::confirmed(&order)?).await?;

    tx.commit().await?;

    Ok(order)
}
```

The main difference from `CreateOrderCommandHandler` is that we already have an order in the database. Here we start the transaction before loading it. The call to `order.confirm()` is synchronous and doesn’t do any I/O. If it returns an error, neither repository writes anything.

What I like about managing the transaction in the use case is that the repositories don’t have to call each other. The same `OrdersPgRepository` handles a standalone read and a command that needs a row lock. If the outbox insert fails, the status update rolls back too.

The repository returns `Option<Order>`. The handler rolls back explicitly on a missing order or a rejected transition, releasing the lock and returning the connection for reuse. The HTTP adapter maps these cases to `404` and `409` respectively.

## The order domain model

### How the domain model is structured

Let’s open [`order.rs`](src/orders/domain/order.rs) and look at the order we just confirmed. Where did the two MacBooks go? Which price will we charge if Catalog changes it tomorrow? And which fields did `order.confirm()` change?

```rust
/// An order with its current state and the line items recorded at checkout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OrderSnapshot {
    #[serde(flatten)]
    pub checkout: Checkout,
    #[serde(flatten)]
    pub milestones: Milestones,
    /// ID of the order.
    pub id: OrderId,
    /// ID of the customer who placed the order.
    pub customer_id: CustomerId,
    /// Current state in the order lifecycle.
    pub status: OrderStatus,
    /// Revision number that increases when the order state changes.
    pub version: OrderVersion,
    /// Three-letter currency code used for all amounts in the order.
    pub currency: Currency,
    /// Discounted line totals including tax and delivery, in minor units.
    pub total: Money,
    /// Line items recorded at checkout.
    pub items: Vec<OrderItem>,
    /// Order creation time in UTC, formatted as RFC 3339.
    pub created_at: DateTime<Utc>,
    /// Time of the most recent order update in UTC, formatted as RFC 3339.
    pub updated_at: DateTime<Utc>,
}

/// A validated snapshot. Only lifecycle operations may advance its revision.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "OrderSnapshot")]
pub struct Order(OrderSnapshot);
```

I use `OrderSnapshot` to collect the data needed to reconstruct an order. The PostgreSQL mapper can build this structure because `pub(crate)` makes it visible throughout the crate. A snapshot can still contain inconsistent data. For example, each line can have a valid price while the stored order total is off by one cent.

`Order` is the aggregate root. Its private field lets the domain control how a snapshot becomes a usable order. The mapper calls `Order::try_from`. When we read an order from a Kafka message, `#[serde(try_from = "OrderSnapshot")]` routes it through the same check. Once we have an `Order`, we can read its items as a slice and call methods such as `confirm` and `cancel`.

#### What belongs to an order?

Suppose a customer buys two MacBooks today. Next month the store changes the price, replaces the photos and stops selling that configuration. What should the customer see on the receipt?

Here is one [purchased line](src/orders/domain/order_item.rs) from `OrderSnapshot.items`.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderItem {
    pub product_id: ProductId,
    pub id: OrderItemId,
    pub sku: Sku,
    pub title: String,
    pub description: String,
    pub brand: String,
    pub model: String,
    pub category: String,
    pub image_urls: Vec<String>,
    pub attributes: std::collections::BTreeMap<String, String>,
    pub list_price: Money,
    pub unit_price: Money,
    pub quantity: Quantity,
    pub subtotal: Money,
    pub discount: Money,
    pub tax: Money,
    pub total: Money,
}
```

Both laptops occupy one line with a quantity of two. `product_id` identifies the laptop in Catalog. `id` identifies this particular line on the receipt. If the customer buys another laptop of the same model next week, the two lines will share a `ProductId` and have different `OrderItemId` values.

We copy the product details and prices at checkout. The first URL is the cover image. Memory and storage describe the selected laptop. A pair of headphones can have a completely different set of attributes. The URLs are snapshots of references, so the image host still needs to keep those files available.

<a href="assets/orders-article-domain.svg"><img src="assets/orders-article-domain.svg" alt="Catalog offers become purchased lines. Private delivery details remain in PostgreSQL." width="800"></a>

#### From checkout terms to the stored totals

The [creation handler](src/orders/usecase/commands/create_order.rs) combines the customer’s choice of channel and fulfillment method with the store’s tax rate and delivery fee. These four inputs form `CheckoutTerms`. [`Checkout::calculate`](src/orders/domain/checkout.rs) uses them and the purchased lines to produce the `Checkout` we keep on the order.

```rust
#[derive(Debug, Clone, Copy)]
pub(crate) struct CheckoutTerms {
    pub sales_channel: SalesChannel,
    pub fulfillment_method: FulfillmentMethod,
    pub tax_rate_bps: TaxRate,
    pub shipping: Money,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checkout {
    pub order_number: OrderNumber,
    pub sales_channel: SalesChannel,
    pub fulfillment_method: FulfillmentMethod,
    pub tax_rate_bps: TaxRate,
    pub shipping: Money,
    pub items_count: u32,
    pub total_quantity: Quantity,
    pub subtotal: Money,
    pub discount: Money,
    pub tax: Money,
}
```

The client selects products and quantities. Catalog supplies the prices. Orders owns the totals and records the applicable terms at checkout.

For our two MacBooks, the pickup total comes to $3,453.84 including tax. Let’s add a pair of AirPods and have the order delivered by courier. This is the order we’ll use in the [Swagger UI walkthrough](#running-the-application).

| Line | List price × units | Discount | Tax | Line total |
| --- | ---: | ---: | ---: | ---: |
| MacBook Pro 14 × 2 | $3,398.00 | $200.00 | $255.84 | $3,453.84 |
| AirPods Pro × 1 | $249.00 | $0.00 | $19.92 | $268.92 |

We add $15 for courier delivery to get **$3,737.76**. Pickup is free. The demo applies 800 basis points (8%) to discounted goods, rounds half up once per line and excludes shipping from tax. These are sample store settings. Payment and full refund use the same recorded total.

This is why we store both `items_count` and `total_quantity`. The first counts lines. The second adds up the units on those lines. `OrderSnapshot.total` is the amount due after we subtract the discount from the subtotal, add tax and include delivery.

#### Status and milestones

When I confirm this order, I want to answer two questions later. What can the customer do next? When did we confirm the order? We keep the current [`OrderStatus`](src/orders/domain/order_status.rs) and the [timestamps](src/orders/domain/checkout.rs) separately.

```rust
/// Current state of the order.
///
/// - `created`: The order is awaiting confirmation.
/// - `confirmed`: The order can be paid.
/// - `payment_pending`: Payment is being processed.
/// - `paid`: Payment succeeded.
/// - `refund_pending`: A full refund is being processed.
/// - `cancelled`: The order was cancelled before payment or after a successful refund.
/// - `completed`: The paid order was marked complete.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Created,
    Confirmed,
    PaymentPending,
    Paid,
    RefundPending,
    Cancelled,
    Completed,
}
```

```rust
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Milestones {
    pub confirmed_at: Option<DateTime<Utc>>,
    pub paid_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub refunded_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

impl Milestones {
    /// Validate the history that led to the current status, including both paths to cancellation.
    pub(super) fn valid_for(&self, status: OrderStatus) -> bool {
        let completed = status == OrderStatus::Completed;
        let cancelled = status == OrderStatus::Cancelled;
        if self.completed_at.is_some() != completed || self.cancelled_at.is_some() != cancelled {
            return false;
        }

        // A successful refund cancels the order in the same transition.
        if self.refunded_at.is_some() && self.refunded_at != self.cancelled_at {
            return false;
        }

        // An unpaid order can be cancelled before or after confirmation.
        match status {
            OrderStatus::Created => self.confirmed_at.is_none() && self.paid_at.is_none(),
            OrderStatus::Confirmed | OrderStatus::PaymentPending => self.confirmed_at.is_some() && self.paid_at.is_none(),
            OrderStatus::Paid | OrderStatus::RefundPending | OrderStatus::Completed => self.confirmed_at.is_some() && self.paid_at.is_some(),
            OrderStatus::Cancelled if self.paid_at.is_some() => self.confirmed_at.is_some() && self.refunded_at.is_some(),
            OrderStatus::Cancelled => self.refunded_at.is_none(),
        }
    }
}
```

Confirmation changes `Created` to `Confirmed`, advances the revision from 1 to 2 and sets `confirmed_at` and `updated_at` to the same instant. Later, when the order reaches `Paid`, we can still tell when it was confirmed.

What if a stored order says `paid` but has no `paid_at`? When we restore the order, `Milestones::valid_for` rejects it. Cancellation is more interesting. We can cancel an unpaid order before or after confirmation. Once a customer has paid, the order keeps its payment time and a successful refund sets `refunded_at` and `cancelled_at` to the same instant. The [restoration tests](tests/unit/orders/order.rs) exercise both paths by changing one timestamp at a time.

In Rust we read `snapshot.checkout.order_number` and `snapshot.milestones.confirmed_at`. The two `#[serde(flatten)]` attributes on `OrderSnapshot` put `order_number` and `confirmed_at` alongside `id` in the serialized order. The [PostgreSQL adapter](src/orders/repository/postgres/orders_repository.rs) stores `checkout` and `milestones` in separate JSON columns. That lets it update the timestamps without rewriting the checkout terms.

#### Why the delivery address lives separately

Where is the customer’s phone number? We receive it in the same request, but a worker settling a payment only needs the commercial data. Here are the [private delivery types](src/orders/domain/checkout.rs).

```rust
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recipient {
    pub first_name: String,
    pub last_name: String,
    pub email: Email,
    pub phone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryAddress {
    pub country_code: CountryCode,
    pub state: String,
    pub city: String,
    pub postal_code: String,
    pub address_line_1: String,
    pub address_line_2: Option<String>,
    pub delivery_instructions: Option<String>,
}

/// Private checkout data never belongs to the event snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct DeliveryDetails {
    pub recipient: Recipient,
    pub delivery_address: Option<DeliveryAddress>,
}
```

`Email` checks the address supplied by the recipient. `CountryCode` checks the two uppercase letters in a courier address. [`DeliveryDetails::valid_for`](src/orders/domain/checkout.rs) has the context to check a different rule. Courier delivery requires an address and pickup requires it to be absent.

We save the delivery details in the same transaction as the order. The [detail query](src/orders/usecase/queries/get_order.rs) loads them separately. Since the outbox serializer receives only the order, these contact fields stay out of Kafka, retries and search.

#### How a payment refers to the order

The [billing operation](src/orders/domain/billing_operation.rs) has its own identity and lifecycle. Here’s what we record when we ask the provider to charge the customer or issue a refund.

```rust
/// A payment or refund for the full order amount.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BillingSnapshot {
    /// ID shared by the Orders service and the billing provider for this operation.
    pub id: BillingOperationId,
    /// ID of the order associated with the operation.
    pub order_id: OrderId,
    /// Older settled operations predate revision tracking.
    #[serde(skip)]
    pub order_version: Option<OrderVersion>,
    /// Whether this operation is a payment or a refund.
    pub kind: BillingKind,
    /// Current processing status.
    pub status: BillingStatus,
    /// ID of the original payment for a refund.
    pub payment_id: Option<BillingOperationId>,
    /// Amount to charge or refund, in minor currency units such as cents for USD.
    pub amount: Money,
    /// Three-letter currency code for the billing amount.
    pub currency: Currency,
}

/// A payment or a refund with a stable provider operation ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "BillingSnapshot")]
pub struct BillingOperation(BillingSnapshot);
```

For the courier order above, requesting payment moves the order to `PaymentPending` at revision 3. The operation records that revision, the order ID, the amount of 373,776 cents and the currency USD. A refund gets a new operation ID and refers to the original charge through `payment_id`.

`#[serde(skip)]` leaves `order_version` out of the serialized billing operation. The [database mapper](src/orders/repository/postgres/mappers.rs) reads it from a dedicated column. Older settled rows can have no revision. A pending operation needs a matching revision before the worker can act on it. We’ll see [what can go wrong with a late reply](#why-the-order-revision-matters) when we get to payments.

### Newtypes and Value Objects

#### Strongly typed identifiers

Take the endpoint that looks up a billing operation.

```text
GET /api/v1/orders/{order_id}/operations/{operation_id}
```

Both path parameters arrive as UUIDs. Imagine we kept them that way in the repository. Compare these two signatures. The first is hypothetical. The second comes from the [`BillingRepository` trait](src/orders/ports/billing_repository.rs).

```rust
async fn get_billing_operation_by_order_id_and_operation_id(
    &self,
    order_id: Uuid,
    billing_operation_id: Uuid,
) -> Result<Option<BillingOperation>, OrdersError>;
```

```rust
async fn get_billing_operation_by_order_id_and_operation_id(
    &self,
    order_id: OrderId,
    billing_operation_id: BillingOperationId,
) -> Result<Option<BillingOperation>, OrdersError>;
```

With the first signature, passing `billing_operation_id` before `order_id` compiles. With the second, Rust reports that it expected `OrderId` and found `BillingOperationId`. A type alias such as `type OrderId = Uuid` would still allow the swap.

Here is the complete [`OrderId` implementation](src/orders/domain/identifiers.rs).

```rust
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderId(Uuid);

impl From<Uuid> for OrderId {
    fn from(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl OrderId {
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for OrderId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}
```

`From<Uuid>` wraps an already parsed UUID. `as_uuid()` gives the database adapter the UUID it needs for a query. `Display` lets us include the ID in a URL or a trace. `#[serde(transparent)]` keeps the same UUID representation in JSON. We use the same pattern for `CustomerId`, `ProductId`, `OrderItemId` and `BillingOperationId`.

The compiler can check which kind of ID we pass. It can’t check whether a particular operation belongs to the order in the URL. The [SQL query](src/orders/repository/postgres/queries.rs) still has to match both IDs with `WHERE order_id = $1 AND id = $2`.

#### Value Objects and business invariants

An order line has an identity. A quantity has a value. Two quantities of two units compare equal regardless of which request supplied them. There’s also a rule we want every quantity to satisfy. Here’s how [`Quantity`](src/orders/domain/values.rs) enforces it.

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct Quantity(u32);

impl TryFrom<u32> for Quantity {
    type Error = OrderError;

    fn try_from(units: u32) -> Result<Self, Self::Error> {
        if units > 0 {
            return Ok(Self(units));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl Quantity {
    pub fn units(self) -> u32 {
        self.0
    }
}
```

The field is private, so code outside the defining module can’t construct `Quantity(0)`. The [HTTP adapter](src/orders/api/http/dto/requests.rs) converts the incoming `u32` with `TryFrom`. Zero produces a validation error before we call Catalog. Serde uses the same conversion when reading a snapshot. On the way out, the quantity is still a JSON number.

The configured upper limit belongs to the handler. Lowering that limit tomorrow should still let us read yesterday’s larger order.

#### Prices, quantities and tax

The store uses integer cents for money and basis points for tax. Both can be zero. A 100% rate is 10,000 basis points. Here’s the [type that checks the rate](src/orders/domain/values.rs).

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u16")]
pub struct TaxRate(u16);

impl TryFrom<u16> for TaxRate {
    type Error = OrderError;

    fn try_from(basis_points: u16) -> Result<Self, Self::Error> {
        if basis_points <= 10_000 {
            return Ok(Self(basis_points));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl TaxRate {
    pub fn basis_points(self) -> u16 {
        self.0
    }
}
```

Now look at the arguments to `Money::for_quantity` and `Money::tax`. A caller has to supply the right unit for each operation. Here’s the complete [`Money` implementation](src/orders/domain/values.rs).

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "i64")]
pub struct Money(i64);

impl TryFrom<i64> for Money {
    type Error = OrderError;

    fn try_from(cents: i64) -> Result<Self, Self::Error> {
        if cents >= 0 {
            return Ok(Self(cents));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl Money {
    pub fn cents(self) -> i64 {
        self.0
    }

    pub const ZERO: Self = Self(0);

    pub fn checked_add(self, other: Self) -> Result<Self, OrderError> {
        self.0.checked_add(other.0).map(Self).ok_or(OrderError::TotalOverflow)
    }

    pub fn checked_sub(self, discount: Self) -> Result<Self, OrderError> {
        Self::try_from(self.0 - discount.0)
    }

    pub fn for_quantity(self, quantity: Quantity) -> Result<Self, OrderError> {
        self.0.checked_mul(i64::from(quantity.units())).map(Self).ok_or(OrderError::TotalOverflow)
    }

    pub fn tax(self, rate: TaxRate) -> Result<Self, OrderError> {
        // Round half up once per line, before adding shipping.
        let rounded = (i128::from(self.0) * i128::from(rate.basis_points()) + 5000) / 10000;

        i64::try_from(rounded).map(Self).map_err(|_| OrderError::TotalOverflow)
    }
}
```

For our two laptops, the [Catalog adapter](src/orders/client/catalog_client.rs) converts the discounted price of 159,900 cents into `Money`. [`OrderItem::from_catalog_product`](src/orders/domain/order_item.rs) calls `line_amounts` and assigns the line a UUID v7. Multiplying by two gives 319,800 taxable cents. At 800 basis points, the tax is 25,584 cents. That gives the $3,453.84 line total on the receipt.

The rounding point matters. For a 25-cent line at 2%, the tax comes to half a cent. We round it up to one cent. The calculation uses `i128` for the intermediate product. Multiplication by quantity and addition of amounts report overflow through `OrderError::TotalOverflow`.

#### When a primitive is enough

Look back at `OrderItem`. Why does `sku` have its own type while `title`, `description`, `brand` and `model` use `String`? We use the SKU independently in Catalog offers, purchased lines and search filters. Each of those paths needs a nonblank code. The descriptive fields share a presence check on the line. There’s no separate operation we need to perform on a `Brand` or a `Title` here.

These are the remaining [string value objects](src/orders/domain/values.rs). I’ve grouped the declarations here and left out the implementations so we can compare their storage and deserialization rules. Each `TryFrom<String>` implementation checks the condition described below.

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Sku(String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Currency(String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct CountryCode(String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Email(String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct OrderNumber(String);
```

| Type | What it checks |
| --- | --- |
| `Sku` | At least one character remains after trimming whitespace. The original code is preserved. |
| `Currency` | Three uppercase ASCII letters. Orders separately checks that the currency is USD. |
| `CountryCode` | Two uppercase ASCII letters. |
| `Email` | The first `@` has a nonempty part on either side. This is a basic format check. |
| `OrderNumber` | `ORD-` followed by 32 uppercase hexadecimal digits. Recalculating checkout also checks that the number matches this order’s ID. |

### What does a price mean at each boundary?

A MacBook costs $1,599.00 after the discount. In a public order response its `unit_price` is the string `"1599.00"`. The aggregate holds a `Money` value of 159,900 cents. PostgreSQL, the event and the Elasticsearch document store the integer `159900`. The order carries the `Currency` shared by its lines. The internal Catalog and Billing contracts also use cents.

The [HTTP adapter](src/orders/api/http/money.rs) divides by 100 and pads the remainder to two digits. It parses search bounds in the other direction with checked integer arithmetic. For example, `GET /api/v1/orders/search?min_unit_price=1599.00` produces an inclusive lower bound of 159,900 cents. A third decimal place returns HTTP 400. The client never supplies the price at checkout.

The [search query](src/orders/usecase/queries/search_orders.rs) carries price bounds as `Money` and quantity bounds as `Quantity`. The serialized filters still contain numbers, so the cursor uses the same input when it checks the filter fingerprint.

One field depends on where it appears. In a numbered search response, `total` at the root counts matches. Within each order, `total` is the USD amount including tax and delivery.

### Rich domain model

The REST command handler and the billing reconciler use the same aggregate methods. Both have to follow the transitions allowed by `OrderStatus`. There’s no public `set_status` method.

Remember the `order.confirm()` call in the command handler? Here’s [`Order::confirm`](src/orders/domain/order.rs).

```rust
/// Advance a newly created order to the state that permits payment.
pub fn confirm(&mut self) -> Result<(), OrderError> {
    self.apply_status(self.status().confirm()?)
}
```

The current state decides whether we can confirm the order. I keep that decision in [`OrderStatus::confirm`](src/orders/domain/order_status.rs).

```rust
/// Confirms a new order.
pub(super) fn confirm(self) -> Result<Self, OrderError> {
    match self {
        Self::Created => Ok(Self::Confirmed),
        _ => Err(OrderError::InvalidTransition),
    }
}
```

Let’s take cancellation as an example. In [`OrderStatus::cancel`](src/orders/domain/order_status.rs) the current status determines which event we can produce.

```rust
/// Cancels an unpaid order or starts a refund.
pub(super) fn cancel(self) -> Result<OrderEventType, OrderError> {
    match self {
        Self::Created | Self::Confirmed => Ok(OrderEventType::Cancelled),
        Self::Paid => Ok(OrderEventType::RefundRequested),
        _ => Err(OrderError::InvalidTransition),
    }
}
```

How does the aggregate apply that decision? Let’s look at [`Order::cancel`](src/orders/domain/order.rs).

```rust
/// An already paid order stays pending until the refund settles.
pub fn cancel(&mut self) -> Result<OrderEventType, OrderError> {
    let cancellation_event = self.status().cancel()?;

    self.apply_status(cancellation_event.expected_status())?;

    Ok(cancellation_event)
}
```

Notice the different return types. After `confirm` succeeds, the caller already knows which event to store, so `Result<(), OrderError>` is enough. A successful `cancel` can mean that the order was cancelled or that a refund was requested. Returning the event tells the use case whether to create a billing operation.

<a href="assets/orders-article-lifecycle.svg"><img src="assets/orders-article-lifecycle.svg" alt="Order transitions from creation through confirmation and payment, including declines, cancellation, refunds and completion." width="800"></a>

The event returned by `cancel` is also used in the command handler to decide whether to call the billing repository. I’ll show the complete [cancellation method](#cancelling-a-paid-order) below.

Several transitions share [`apply_status`](src/orders/domain/order.rs). This is where we advance the revision and update the timestamp.

```rust
fn apply_status(&mut self, order_status: OrderStatus) -> Result<(), OrderError> {
    let next_version = self.version().next()?;

    let now = Utc::now();

    match (self.status(), order_status) {
        (OrderStatus::Created, OrderStatus::Confirmed) => self.0.milestones.confirmed_at = Some(now),
        (OrderStatus::PaymentPending, OrderStatus::Paid) => self.0.milestones.paid_at = Some(now),
        (OrderStatus::RefundPending, OrderStatus::Cancelled) => {
            self.0.milestones.refunded_at = Some(now);
            self.0.milestones.cancelled_at = Some(now);
        }
        (_, OrderStatus::Cancelled) => self.0.milestones.cancelled_at = Some(now),
        (_, OrderStatus::Completed) => self.0.milestones.completed_at = Some(now),
        _ => {}
    }

    self.0.status = order_status;
    self.0.version = next_version;
    self.0.updated_at = now;

    Ok(())
}
```

Where does `self.version().next()?` get its rules? Here is [`OrderVersion`](src/orders/domain/values.rs).

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "i64")]
pub struct OrderVersion(i64);

impl TryFrom<i64> for OrderVersion {
    type Error = OrderError;

    fn try_from(revision: i64) -> Result<Self, Self::Error> {
        if revision > 0 {
            return Ok(Self(revision));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl OrderVersion {
    pub fn revision(self) -> i64 {
        self.0
    }

    pub const INITIAL: Self = Self(1);

    pub fn next(self) -> Result<Self, OrderError> {
        self.0.checked_add(1).map(Self).ok_or(OrderError::VersionOverflow)
    }
}
```

A new order starts at revision 1. In `apply_status` I ask for the next revision before changing any fields. If the counter has reached `i64::MAX`, the method returns `VersionOverflow` and the status, timestamps and revision all keep their previous values.

A declined refund takes the order back to `paid`. Only the transition from `payment_pending` to `paid` sets `paid_at`, so a declined refund preserves the original payment time. A successful refund records `refunded_at` and `cancelled_at` together.

### Creating and restoring an aggregate

Where do the initial values come from? In [`Order::create`](src/orders/domain/order.rs) the caller supplies the customer, line items and checkout terms. The aggregate assigns its own identity and first revision. The factory and the snapshot conversion below share [`ORDER_CURRENCY`](src/orders/domain/constants.rs).

```rust
pub(crate) fn create(customer_id: CustomerId, order_items: Vec<OrderItem>, terms: CheckoutTerms) -> Result<Self, OrderError> {
    let id = Uuid::now_v7().into();
    let checkout = Checkout::calculate(id, &order_items, terms)?;
    let total = checkout.total()?;

    let created_at = Utc::now();

    Ok(Self(OrderSnapshot {
        id,
        checkout,
        milestones: Milestones::default(),
        customer_id,
        status: OrderStatus::Created,
        version: OrderVersion::INITIAL,
        total,
        currency: Currency::usd(),
        items: order_items,
        created_at,
        updated_at: created_at,
    }))
}
```

Here is [`line_amounts`](src/orders/domain/order_item.rs), the calculation behind the laptop receipt. We use it twice. First we calculate the amounts when we buy the laptops. Later, when we read the order, we check the stored amounts against the same calculation.

```rust
fn line_amounts(list_price: Money, unit_price: Money, quantity: Quantity, tax_rate_bps: TaxRate) -> Result<(Money, Money, Money, Money), OrderError> {
    let subtotal = list_price.for_quantity(quantity)?;
    let taxable = unit_price.for_quantity(quantity)?;
    let discount = subtotal.checked_sub(taxable)?;

    let tax = taxable.tax(tax_rate_bps)?;
    let total = taxable.checked_add(tax)?;

    Ok((subtotal, discount, tax, total))
}
```

Restoring a stored order through the creation factory would assign a new ID, reset its revision and replace the creation date. I use [`Order::try_from`](src/orders/domain/order.rs) to check the snapshot before accepting it.

```rust
impl TryFrom<OrderSnapshot> for Order {
    type Error = OrderError;

    /// Restore an order only after validating its stored snapshot.
    fn try_from(order_snapshot: OrderSnapshot) -> Result<Self, Self::Error> {
        // Reject lifecycle histories that cannot result from an order transition.
        if !order_snapshot.milestones.valid_for(order_snapshot.status) {
            return Err(OrderError::InvalidSnapshot);
        }

        // Recalculate the total using the prices and terms recorded at checkout.
        let checkout = &order_snapshot.checkout;
        let terms = CheckoutTerms {
            sales_channel: checkout.sales_channel,
            fulfillment_method: checkout.fulfillment_method,
            tax_rate_bps: checkout.tax_rate_bps,
            shipping: checkout.shipping,
        };

        if order_snapshot.currency.as_str() != ORDER_CURRENCY
            || *checkout != Checkout::calculate(order_snapshot.id, &order_snapshot.items, terms)?
            || order_snapshot.total != checkout.total()?
        {
            return Err(OrderError::InvalidSnapshot);
        }

        Ok(Self(order_snapshot))
    }
}
```

The `try_from` attribute on `Order` makes deserialization go through this conversion too. For example, if a serialized snapshot tells us that two items at 159,900 cents each cost 159,900 cents in total, we reject it. We don’t contact Catalog to find out what they cost today.

The [PostgreSQL mapper](src/orders/repository/postgres/mappers.rs) and the [Kafka decoder](src/orders/api/kafka/order_event.rs) both restore an order. They use different input formats and the same snapshot validation.

### What we gain from this design

Let’s follow the same receipt through a few mistakes we could make. The useful question is where we catch each one.

| Mistake | Where we catch it |
| --- | --- |
| Passing the operation ID as the order ID | Rust rejects the call to the typed repository method at compile time. |
| Ordering zero laptops | `Quantity::try_from` rejects the input before the first Catalog request. |
| Storing a plausible but incorrect total | `Order::try_from` recalculates checkout using the recorded lines and terms. |
| Applying an old payment to a newer order revision | `Order::validate_billing_operation` compares the order ID, revision, amount, currency, kind and state before settlement. |

I can reproduce the arithmetic and transition failures in [domain tests](tests/unit/orders) with ordinary Rust values. For example, the [overflow test](tests/unit/orders/order.rs) restores an order at the maximum revision, calls `confirm` and checks that the original state survived. It needs no database or billing provider.

At the boundaries, the [HTTP response](src/orders/api/http/dto/responses.rs) still shows dollar strings. The [outbox event](#saving-an-event-in-the-use-case) and the [Elasticsearch projection](#building-the-order-search-projection) carry the same integer amounts and UUIDs. The event consumer can validate the order before indexing it, and Elasticsearch uses the revision to keep a late event from replacing a newer document.

There’s one more problem. **Rust gives us exclusive access through `&mut self`, but two processes can each load their own copy of the same order.** We still need a transaction and a row lock when we [read and update an existing order](#reading-and-updating-the-order).

## Ports and adapters

Let’s have a look at the dependencies of our [order creation handler](src/orders/usecase/commands/create_order.rs).

```rust
pub struct CreateOrderCommandHandler {
    pub(crate) db_pool: Arc<DbPool>,
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) catalog_client: Arc<dyn CatalogClient>,
    pub(crate) outbox_repository: Arc<dyn OutboxRepository>,
    pub(crate) max_items: NonZeroUsize,
    pub(crate) tax_rate_bps: TaxRate,
    pub(crate) courier_shipping: Money,
    pub(crate) max_quantity: NonZeroU32,
}
```

A port describes what we need from another component. For example, the application needs to load an order, sometimes with a lock, and persist the changes. Here is the [repository trait](src/orders/ports/orders_repository.rs).

```rust
#[async_trait]
pub trait OrdersRepository: Send + Sync {
    /// Persist the initial snapshot in the caller’s transaction.
    async fn insert_order(&self, order: &Order, delivery: &DeliveryDetails) -> Result<(), OrdersError>;

    async fn delivery_by_order_id(&self, order_id: OrderId) -> Result<DeliveryDetails, OrdersError>;

    /// Read one order without taking a row lock.
    async fn get_order_by_id(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError>;

    /// Locks the order row until the transaction ends.
    async fn get_order_by_id_for_update(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError>;

    /// Read a page of matching orders before the optional cursor, newest first.
    async fn list_orders_by_customer_id(&self, customer_orders_filter: &ListCustomerOrdersQuery, order_limit: u32) -> Result<Vec<Order>, OrdersError>;

    /// Store the new order status, revision and update time.
    async fn update_order_status_by_id(&self, order: &Order) -> Result<(), OrdersError>;
}
```

I use `async_trait` for these asynchronous ports and `Arc<dyn OrdersRepository>` to share one `OrdersPgRepository` across several handlers. I can replace the implementation when I build the application without changing the types I pass to Axum. Each call through the trait object uses dynamic dispatch and a boxed future.

I give each PostgreSQL adapter a clone of one `Arc<DbPool>`. Different requests can use the same repository concurrently because each command starts its own scope. The port describes the locking requirement. The adapter enforces it at runtime.

- `executor()` joins an active transaction from that pool or runs a single statement in autocommit. The same read works in a query handler and during validation of a Billing claim.
- `transaction_executor()?` fails before SQL if the transaction is missing. Both inserts in `insert_order`, the locking read and all writes require it. A lock released immediately after the SELECT would offer no protection for the subsequent update.

What happens if I forget to open a transaction before locking the order? Here’s the check in [`DbPool::transaction_executor`](crates/pg-pool/src/context.rs).

```rust
pub fn transaction_executor(&self) -> Result<ContextExecutor<'_>, DbError> {
    let session = self.executor().active()?.ok_or(DbError::TransactionRequired)?;

    Ok(ContextExecutor {
        pool: self,
        required: Some(Arc::downgrade(&session)),
    })
}
```

In [`order_locks_and_writes_reject_autocommit`](tests/container/orders_flow.rs) I try to lock the order, update it and claim a payment without starting a transaction. All three calls fail with `DbError::TransactionRequired` before they reach PostgreSQL.

## Persisting orders in PostgreSQL

### PostgreSQL schema

The three [Orders migrations](migrations/orders) create four application tables. The diagram shows how orders relate to delivery details, billing operations and outbox events.

<a href="assets/orders-article-postgres.svg"><img src="assets/orders-article-postgres.svg" alt="PostgreSQL tables, column types, keys, nullable fields, billing foreign keys and logical outbox reference." width="800"></a>

- `orders.items` holds the purchased product snapshots. The `checkout` JSONB column records the channel, fulfillment method, applied rate, shipping fee and totals. The `milestones` column records successful transitions.
- `order_delivery_details` stores the recipient and address under the same order ID. The order, delivery details and outbox row commit together.
- `billing_operations.order_id` references the order. For a refund, `payment_id` references the original payment in the same table. The worker uses `order_version` to check which revision it can update.
- In `outbox_events`, `aggregate_id` contains the order ID. This is a logical reference. The outbox repository has no foreign key to a specific aggregate table. I store the serialized order in `payload` and the tracing headers separately in `trace_context`.

The partial indexes on pending billing operations and unprocessed outbox rows support the two polling queries we’ll use below.

### Where does the transaction begin?

Compare creation and confirmation. Creation calls Catalog first. Confirmation must lock the row before it can validate the transition. Both handlers install `#[transaction_context]` on entry and call `self.db_pool.start_transaction().await?` at the first step that requires atomicity.

The order and outbox repositories share one connection. I run their statements sequentially in the same task because a task started with `tokio::spawn` won’t inherit the transaction. The appendix explains [how the repositories find the active transaction](#how-transaction-context-works-under-the-hood).

The handler owns the [ContextTransaction](crates/pg-pool/src/context.rs). Confirmed `commit` or `rollback` releases the connection for reuse. An early exit after a database error or cancellation discards an unfinished connection. PostgreSQL rolls back an open transaction when the session ends. If the connection breaks while acknowledging `COMMIT`, the result can be unknown. Check the persisted order and operation before deciding whether a retry is safe.

### Saving the first revision

Let’s go back to our original pickup order for two MacBooks. By the time we reach [`insert_order`](src/orders/repository/postgres/orders_repository.rs), the aggregate has its own ID, a price for each line and a total of 345,384 cents including the demo tax. We already have everything we need to write the order.

```rust
async fn insert_order(&self, order: &Order, delivery: &DeliveryDetails) -> Result<(), OrdersError> {
    let executor = self.db_pool.transaction_executor()?;

    executor
        .execute(
            INSERT_ORDER_SQL,
            &[
                &order.id().as_uuid(),
                &order.customer_id().as_uuid(),
                &order.status().as_str(),
                &order.version().revision(),
                &serde_json::to_value(order.items()).map_err(OrdersError::internal)?,
                &order.total().cents(),
                &order.currency().as_str(),
                &order.created_at(),
                &serde_json::to_value(&order.snapshot().checkout).map_err(OrdersError::internal)?,
                &serde_json::to_value(&order.snapshot().milestones).map_err(OrdersError::internal)?,
            ],
        )
        .await?;

    let details = serde_json::to_value(delivery).map_err(OrdersError::internal)?;

    executor.execute(INSERT_DELIVERY_SQL, &[&order.id().as_uuid(), &details]).await?;

    Ok(())
}
```

Compare the ten parameters with the eleven columns in [`INSERT_ORDER_SQL`](src/orders/repository/postgres/queries.rs).

```sql
INSERT INTO orders (id, customer_id, status, version, checkout, milestones, items, total, currency, created_at, updated_at)
VALUES ($1, $2, $3, $4, $9, $10, $5, $6, $7, $8, $8)
```

Parameter $8 supplies both timestamps. On creation there’s only one point in time to record. We store the items together as JSONB, so a change to the catalog tomorrow won’t affect the price we read back.

By the time `insert_order` returns, we’ve inserted the order and its delivery details. The use case still has to insert the `order.created` event into the outbox before committing. We’ll make that outbox insert fail in the [rollback test](#what-if-the-outbox-insert-fails).

### Reading and updating the order

Let’s go back to confirmation. The command starts the transaction. [`OrdersPgRepository::get_order_by_id_for_update`](src/orders/repository/postgres/orders_repository.rs) then selects the executor that requires that transaction and locks the order.

```rust
async fn get_order_by_id_for_update(&self, order_id: OrderId) -> Result<Option<Order>, OrdersError> {
    query_order_by_id(self.db_pool.transaction_executor()?, GET_ORDER_BY_ID_FOR_UPDATE_SQL, order_id).await
}
```

The locking read and the ordinary read share [`query_order_by_id`](src/orders/repository/postgres/orders_repository.rs). We choose the statement at the call site and use the same conversion for both paths.

```rust
/// Load one order using the selected locking policy.
async fn query_order_by_id(executor: impl DbExecutorExt, find_order_sql: &str, order_id: OrderId) -> Result<Option<Order>, OrdersError> {
    let order_row = executor.query_opt(find_order_sql, &[&order_id.as_uuid()]).await?;

    order_row.as_ref().map(Order::try_from).transpose().map_err(|error| {
        // Separate malformed JSON and invalid order snapshots from database failures.
        if error.is::<serde_json::Error>() || error.is::<OrderError>() {
            return OrdersError::InvalidStoredOrder(error);
        }

        OrdersError::internal(error)
    })
}
```

Here is the [`GET_ORDER_BY_ID_FOR_UPDATE_SQL`](src/orders/repository/postgres/queries.rs) statement that makes a competing confirmation wait.

```sql
SELECT id, customer_id, status, version, checkout, milestones, items, total, currency, created_at, updated_at
FROM orders
WHERE id = $1
FOR UPDATE
```

After the domain accepts the transition, [`update_order_status_by_id`](src/orders/repository/postgres/orders_repository.rs) writes the new state through the same transaction.

```rust
async fn update_order_status_by_id(&self, order: &Order) -> Result<(), OrdersError> {
    let executor = self.db_pool.transaction_executor()?;

    executor
        .execute(
            UPDATE_ORDER_STATUS_BY_ID_SQL,
            &[
                &order.id().as_uuid(),
                &order.status().as_str(),
                &order.version().revision(),
                &order.updated_at(),
                &serde_json::to_value(&order.snapshot().milestones).map_err(OrdersError::internal)?,
            ],
        )
        .await?;

    Ok(())
}
```

The parameters correspond to the columns in [`UPDATE_ORDER_STATUS_BY_ID_SQL`](src/orders/repository/postgres/queries.rs).

```sql
UPDATE orders
SET status = $2,
    version = $3,
    updated_at = $4,
    milestones = $5
WHERE id = $1
```

You may have noticed that the update has no `WHERE version = ...` condition. For this command we use pessimistic locking. Let’s see what happens if two instances receive a confirmation request for our order at about the same time.

| Step | Instance A | Instance B |
| --- | --- | --- |
| 1 | Locks the row at version 1 | |
| 2 | Calls `order.confirm()` | Tries to lock the same row and waits |
| 3 | Writes version 2 and the event, then commits | |
| 4 | | Reads the confirmed order |
| 5 | | `order.confirm()` returns `InvalidTransition` |

Assuming both requests have time to finish, one gets a confirmed order and the other gets a conflict. We have one new revision and one confirmation event. If the first transaction rolls back, the second one can still confirm the order.

This example assumes the second request has time to wait. If its deadline expires, the client may receive a timeout before the lock becomes available. The outcome of the first transaction is independent of that timeout.

Both instances use the same SQL. The second instance gets the updated order after the first commit and calls the same domain method with a different status.

There is a cost to holding a row lock across several statements. Requests for the same order have to wait. This is one of the reasons why you won’t find the call to our payment provider between the SELECT and the UPDATE.

## Wiring everything together

Here’s how I wire the application together in [`OrderServices::new`](src/app/dependencies.rs). The caller supplies both HTTP clients and an [outbox repository](src/app/mod.rs) built with the same pool. Inside the constructor I give the Orders and Billing repositories a clone of that `Arc<DbPool>`. Each command can now open a transaction that all three repositories can use.

```rust
pub fn new(
    db_pool: Arc<DbPool>,
    outbox_repository: Arc<dyn OutboxRepository>,
    catalog_client: Arc<dyn CatalogClient>,
    billing_client: Arc<dyn BillingClient>,
    orders_settings: &OrdersSettings,
) -> anyhow::Result<Self> {
    let orders_repository = Arc::new(OrdersPgRepository::new(db_pool.clone()));
    let billing_repository = Arc::new(BillingPgRepository::new(db_pool.clone()));
```

Now compare the dependencies of `CreateOrderCommandHandler` and `PayOrderCommandHandler`. Can you find both HTTP clients in this list of handlers?

```rust
    let handlers = OrderHandlers {
        create_order_command_handler: Arc::new(CreateOrderCommandHandler {
            db_pool: db_pool.clone(),
            orders_repository: orders_repository.clone(),
            catalog_client,
            outbox_repository: outbox_repository.clone(),
            max_items: orders_settings.max_items,
            max_quantity: orders_settings.max_quantity,
            tax_rate_bps: orders_settings.tax_rate_bps.try_into()?,
            courier_shipping: orders_settings.courier_shipping.try_into()?,
        }),
        confirm_order_command_handler: Arc::new(ConfirmOrderCommandHandler {
            db_pool: db_pool.clone(),
            orders_repository: orders_repository.clone(),
            outbox_repository: outbox_repository.clone(),
        }),
        pay_order_command_handler: Arc::new(PayOrderCommandHandler {
            db_pool: db_pool.clone(),
            orders_repository: orders_repository.clone(),
            billing_repository: billing_repository.clone(),
            outbox_repository: outbox_repository.clone(),
        }),
        cancel_order_command_handler: Arc::new(CancelOrderCommandHandler {
            db_pool: db_pool.clone(),
            orders_repository: orders_repository.clone(),
            billing_repository: billing_repository.clone(),
            outbox_repository: outbox_repository.clone(),
        }),
        complete_order_command_handler: Arc::new(CompleteOrderCommandHandler {
            db_pool: db_pool.clone(),
            orders_repository: orders_repository.clone(),
            outbox_repository: outbox_repository.clone(),
        }),
        get_order_query_handler: Arc::new(GetOrderQueryHandler {
            orders_repository: orders_repository.clone(),
        }),
        list_customer_orders_query_handler: Arc::new(ListCustomerOrdersQueryHandler {
            orders_repository: orders_repository.clone(),
            max_list_limit: orders_settings.max_list_limit,
        }),
        get_billing_operation_query_handler: Arc::new(GetBillingOperationQueryHandler {
            billing_repository: billing_repository.clone(),
        }),
    };
```

`CreateOrderCommandHandler` gets the Catalog client. `PayOrderCommandHandler` gets the billing repository so it can save the payment request. Here’s where we finally use `billing_client`.

```rust
    let billing_reconciler = BillingReconciler {
        db_pool,
        orders_repository,
        billing_repository,
        outbox_repository,
        billing_client,
        lock_ms: orders_settings.billing_lock_ms.get().try_into()?,
        retry_ms: orders_settings.billing_retry_ms.get().try_into()?,
    };

    Ok(Self {
        handlers,
        reconciler: Arc::new(billing_reconciler),
    })
}
```

Only the reconciler receives the Billing client. I can see from the constructor which part of the application can actually submit a charge.

The application creates the HTTP clients during initialization. We reuse them across requests. In the integration tests we can use the same constructor with a Billing implementation which deliberately loses a response. There is no need to change the command handler for this.

The [application bootstrap](src/app/mod.rs) is also where we start the background work. Publishing events, cleaning up processed events, checking billing operations and consuming order events for search have different lifetimes from an individual HTTP request. Search can be disabled. We can still create an order and get it by ID without starting the search consumers.

## Transactional Outbox

### Why do we need a transactional outbox?

Let’s say we have to insert an order into PostgreSQL and publish an `order.created` message to Kafka. A consumer will use this message to create a document in Elasticsearch. The problem is that we have two separate operations and a PostgreSQL transaction only covers one of them.

For example, we open a transaction, insert the order, send the message to Kafka and commit. Kafka accepts the message but the commit fails. Our consumer can now save an order in Elasticsearch which we don’t have in PostgreSQL. If we change the order of the last two operations, the application can stop after the commit and before sending the message. In this case we have an order in PostgreSQL and no event for the consumer.

The idea of the **Transactional Outbox** pattern is quite simple. In the same transaction we insert the order into the `orders` table and the message into the `outbox_events` table. Now either both inserts are committed or both are rolled back. After the commit we have everything we need to publish the message even if the application restarts.

We can publish these messages using change data capture or polling. Here I use a polling publisher. It selects a batch of unprocessed events, sends them to Kafka, waits for delivery reports and marks the published rows as processed. We can still send the same message more than once. We’ll see how the consumer handles this with the order version.

### Saving an event in the use case

Remember the second write in `ConfirmOrderCommandHandler::handle`? Here’s how [`OrderOutboxEvent`](src/orders/usecase/events/order_outbox_event.rs) builds the snapshot for that write.

```rust
/// Builds order snapshots for the transactional outbox.
pub(in crate::orders::usecase) struct OrderOutboxEvent;

impl OrderOutboxEvent {
    pub fn created(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::Created)
    }

    pub fn confirmed(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::Confirmed)
    }

    pub fn payment_requested(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::PaymentRequested)
    }

    pub fn completed(order: &Order) -> Result<NewOutboxEvent, OrdersError> {
        Self::from_event_type(order, OrderEventType::Completed)
    }

    pub fn from_event_type(order: &Order, order_event_type: OrderEventType) -> Result<NewOutboxEvent, OrdersError> {
        debug_assert_eq!(order.status(), order_event_type.expected_status());

        Ok(NewOutboxEvent {
            id: OutboxEventId::new_v7(),
            aggregate_type: OrderEventType::AGGREGATE_TYPE,
            aggregate_id: order.id().as_uuid(),
            event_type: order_event_type.as_str(),
            payload: serde_json::to_value(order).map_err(OrdersError::internal)?,
        })
    }
}
```

The producer and the Kafka consumer agree on the aggregate type through [`OrderEventType::AGGREGATE_TYPE`](src/orders/domain/events.rs). The header name is shared by all producers. Its value identifies the aggregate that produced this event.

[OutboxPgRepository::create_outbox_event](src/outbox/repository/outbox_pg_repository.rs) binds the envelope to the insert. It requires the caller’s transaction. Preparation and execution failures retain the underlying database error and the [insert operation name](src/outbox/repository/constants.rs).

```rust
#[tracing::instrument(
    name = "OutboxRepository.create_outbox_event",
    skip_all,
    fields(event_id = %new_outbox_event.id, event_type = new_outbox_event.event_type, aggregate_id = %new_outbox_event.aggregate_id)
)]
async fn create_outbox_event(&self, new_outbox_event: &NewOutboxEvent) -> Result<(), OutboxError> {
    let executor = self.db_pool.transaction_executor()?;

    let trace_context = Json(current_trace_context());

    executor
        .execute(
            INSERT_OUTBOX_EVENT_SQL,
            &[
                &new_outbox_event.id.0,
                &new_outbox_event.aggregate_type,
                &new_outbox_event.aggregate_id,
                &new_outbox_event.event_type,
                &new_outbox_event.payload,
                &trace_context,
            ],
        )
        .await
        .map_err(|error| database_error(INSERT_EVENT_ERROR, error))?;

    Ok(())
}
```

You can follow the argument order in [`INSERT_OUTBOX_EVENT_SQL`](src/outbox/repository/queries.rs).

```sql
INSERT INTO outbox_events (id, aggregate_type, aggregate_id, event_type, payload, trace_context)
VALUES ($1, $2, $3, $4, $5, $6)
```

We generate a separate event ID and use the order ID as the aggregate ID. The payload is a snapshot of the order after the transition. The event type tells us what happened.

For example, `order.confirmed` and `order.payment_declined` both have `confirmed` in the snapshot. For the search index this status is enough. For a consumer sending a payment notification we also need the event type.

### Polling publisher

The **outbox relay** is the background task that moves events from PostgreSQL to Kafka. Two components share the work. [`OutboxRelay`](src/outbox/relay.rs) selects and locks pending rows, then decides when to mark them processed and commit. [`KafkaOutboxPublisher`](src/outbox/publisher/kafka_outbox_publisher.rs) builds Kafka records and waits for the broker to acknowledge them.

<a href="assets/orders-article-relay.svg"><img src="assets/orders-article-relay.svg" alt="OutboxRelay locks a batch, sends it through the Kafka publisher, marks the records processed and commits." width="800"></a>

In [run_publishing](src/outbox/relay.rs) the relay calls `publish_batch` independently of the HTTP handler. We have two transactions here. The first one saved the order and the event. The second one locks the events for publication. The consumer can start as soon as Kafka delivers the record, even if the publisher is still updating PostgreSQL.

The relay starts with [`LOCK_UNPROCESSED_OUTBOX_EVENTS_SQL`](src/outbox/repository/queries.rs). What happens to those locks while we wait for Kafka?

```sql
SELECT id, aggregate_type, aggregate_id, event_type, payload, trace_context, created_at
FROM outbox_events
WHERE processed_at IS NULL
ORDER BY id
LIMIT $1
FOR UPDATE SKIP LOCKED
```

The lifetime of the transaction is easiest to see in [`OutboxRelay::publish_batch`](src/outbox/relay.rs). Look at the empty batch path and where we commit after a successful publish. If the timer expires, the relay returns [`PUBLISH_BATCH_TIMEOUT_ERROR`](src/outbox/constants.rs) before it marks any events as processed.

```rust
/// Publishes one batch in a transaction: lock → publish → mark processed → commit.
/// If commit is not acknowledged, publication may be repeated.
#[tracing::instrument(name = "OutboxRelay.publish_batch", skip_all, fields(published_count = tracing::field::Empty))]
#[transaction_context]
async fn publish_batch(&self) -> Result<usize, OutboxError> {
    let tx = self.db_pool.start_transaction().await.log_span_err(BEGIN_TRANSACTION_ERROR)?;

    let outbox_events = self
        .outbox_repository
        .lock_unprocessed_outbox_events(self.outbox_config.batch_size)
        .await
        .record_span_err(LOCK_EVENTS_ERROR)?;

    if outbox_events.is_empty() {
        tx.rollback().await.log_span_err(ROLLBACK_EMPTY_BATCH_ERROR)?;

        return Ok(0);
    }

    let publish_timeout = self.outbox_config.publish_timeout();

    let publication = tokio::time::timeout(publish_timeout, self.outbox_publisher.publish_outbox_events(&outbox_events))
        .await
        .map_err(|_| {
            tracing::error!(
                timeout_ms = publish_timeout.as_millis(),
                count = outbox_events.len(),
                "outbox batch publish timed out"
            );
            OutboxError::Internal(anyhow!(PUBLISH_BATCH_TIMEOUT_ERROR))
        })
        .and_then(|publication| publication.record_span_err(PUBLISH_EVENTS_ERROR));
    if let Err(error) = publication {
        tx.rollback().await.log_span_err(ROLLBACK_UNPUBLISHED_BATCH_ERROR)?;

        return Err(error);
    }

    let outbox_event_ids: Vec<OutboxEventId> = outbox_events.iter().map(|outbox_event| outbox_event.id).collect();

    self.outbox_repository
        .mark_outbox_events_processed_by_ids(&outbox_event_ids)
        .await
        .record_span_err(MARK_PROCESSED_ERROR)?;

    tx.commit().await.log_span_err(COMMIT_TRANSACTION_ERROR)?;

    tracing::Span::current().record("published_count", outbox_events.len());

    Ok(outbox_events.len())
}
```

During confirmation the second request had to wait to see the result of the first one. A publisher can do useful work on other orders while its peers are busy. With `SKIP LOCKED`, each publisher takes a batch of available rows.

We keep the transaction open, publish the batch, mark the published IDs as processed and commit. Empty batches and failed publications explicitly roll back. The cleanup loop calls `delete_processed_batch` with a separate context and transaction for each batch.

This is one place where I deliberately keep a transaction open during a network call. The locks tell other publishers which records are in progress. This keeps the coordination simple, but a slow broker ties up a connection and holds the locks longer. We’ll use a different approach for Billing, where we might wait minutes for a final answer.

Have a look at the [configuration](config/config.yaml). The example takes up to 100 events, polls every 500 ms and goes straight to the next batch after a full one. The Kafka message timeout is 4 seconds and the relay bounds the batch publish call at 5 seconds. That leaves room for a delivery error to reach the relay. The 5-second timer wraps the batch publish call. Acquiring the connection and committing the transaction take additional time.

What if one record is too large for the topic? Kafka can accept the other records and reject that one. The relay rolls back the entire batch. With a single relay, the next poll can select the same rows again, delaying later orders and publishing duplicates. The consumer can only forward records that reached the main topic, so this failure happens before the dead-letter topic can help.

If search falls behind, I check [how many events are waiting and how old the oldest one is](documentation/observability.md#outbox-backlog). A growing age and a repeated event ID in the publisher logs give me a place to start. I also check delivery time and pool usage before adding publishers, since each one can hold a connection while it waits for Kafka.

## Domain events and Kafka

Our [Kafka publisher](src/outbox/publisher/kafka_outbox_publisher.rs) sends order events to `orders.events.v1` in the default configuration. The key is the order ID. We include the event ID, event type, aggregate type and available trace context in the [Kafka headers](src/infra/kafka/constants.rs).

For a single record, [`enqueue_outbox_event`](src/outbox/publisher/kafka_outbox_publisher.rs) builds the Kafka message and gives us a future for the delivery result. I separate [errors queuing the record from errors waiting for delivery](src/outbox/publisher/constants.rs) because a record can already be in the producer queue when we lose the connection.

```rust
/// Continue the original request trace and inject the producer span into the Kafka headers.
/// Return the span with the delivery future so it stays open until Kafka responds.
fn enqueue_outbox_event(&self, outbox_event: &OutboxEvent) -> Result<(DeliveryFuture, Span), OutboxError> {
    let event_id = outbox_event.id.to_string();
    let aggregate_id = outbox_event.aggregate_id.to_string();
    let event_payload = serde_json::to_vec(&outbox_event.payload).map_err(|error| publish_error(SERIALIZE_PAYLOAD_ERROR, outbox_event, error))?;

    let publish_span = tracing::info_span!(
        "OutboxPublisher.publish_outbox_event",
        otel.name = format!("{} publish", self.topic),
        otel.kind = "producer",
        messaging.system = "kafka",
        messaging.destination.name = %self.topic,
        messaging.message.id = %outbox_event.id,
        event_type = outbox_event.event_type,
        aggregate_id = %outbox_event.aggregate_id,
    );

    #[expect(clippy::let_underscore_must_use, reason = "Trace propagation failure must not interrupt Kafka publication")]
    let _ = publish_span.set_parent(extract_trace_context(&outbox_event.trace_context));

    let trace_context = publish_span.in_scope(current_trace_context);

    // Omit empty trace state when propagating the producer context.
    let kafka_headers = trace_context.iter().filter(|(_, header_value)| !header_value.is_empty()).fold(
        OwnedHeaders::new_with_capacity(3 + trace_context.len())
            .insert(Header {
                key: EVENT_ID_HEADER,
                value: Some(&event_id),
            })
            .insert(Header {
                key: EVENT_TYPE_HEADER,
                value: Some(&outbox_event.event_type),
            })
            .insert(Header {
                key: AGGREGATE_TYPE_HEADER,
                value: Some(&outbox_event.aggregate_type),
            }),
        |kafka_headers, (header_key, header_value)| {
            kafka_headers.insert(Header {
                key: header_key,
                value: Some(header_value),
            })
        },
    );

    let kafka_record = FutureRecord::to(&self.topic).key(&aggregate_id).payload(&event_payload).headers(kafka_headers);

    let delivery_future = publish_span.in_scope(|| {
        self.kafka_producer
            .send_result(kafka_record)
            .map_err(|(error, _)| publish_error(ENQUEUE_EVENT_ERROR, outbox_event, error))
    })?;

    Ok((delivery_future, publish_span))
}
```

When is the relay allowed to mark the whole batch as processed? Let’s look at how [`publish_outbox_events`](src/outbox/publisher/kafka_outbox_publisher.rs) waits for those results.

```rust
#[tracing::instrument(name = "OutboxPublisher.publish_outbox_events", skip_all, fields(count = outbox_events.len(), topic = %self.topic))]
async fn publish_outbox_events(&self, outbox_events: &[OutboxEvent]) -> Result<(), OutboxError> {
    // Enqueue the full batch in ID order before waiting for delivery reports.
    let pending_deliveries = outbox_events
        .iter()
        .map(|outbox_event| self.enqueue_outbox_event(outbox_event).map(|delivery_with_span| (outbox_event, delivery_with_span)))
        .collect::<Result<Vec<_>, _>>()?;

    // Keep each producer span open until delivery completes.
    for (outbox_event, (delivery_future, publish_span)) in pending_deliveries {
        async {
            delivery_future
                .await
                .map_err(|error| publish_error(AWAIT_DELIVERY_ERROR, outbox_event, error))?
                .map_err(|(error, _)| publish_error(DELIVER_EVENT_ERROR, outbox_event, error))?;

            tracing::debug!(event_id = %outbox_event.id, event_type = outbox_event.event_type, aggregate_id = %outbox_event.aggregate_id, "outbox event published");

            Ok::<_, OutboxError>(())
        }
        .instrument(publish_span)
        .await?;
    }

    tracing::info!(count = outbox_events.len(), "outbox batch published");

    Ok(())
}
```

Suppose Kafka acknowledges a batch, and then the process exits before committing the processed markers. PostgreSQL still lists those records as pending. The next publisher will send them again.

A partial batch failure can produce duplicates as well. This is **at-least-once delivery**. The useful question for each consumer is what happens if it applies the same event twice. We’ll answer that for search using the order revision.

Even two successful publishers can deliver snapshots out of order. Instance A locks an earlier event. Instance B skips that row and publishes a later event for the same order first. The Kafka key gets the records to the same partition, but the broker only sees the sequence in which they arrive.

One thing to be careful with if you reuse this implementation is the event contract. We serialize the aggregate directly into the outbox. Renaming a serialized field can affect a consumer processing yesterday’s messages, including messages waiting in a retry topic. I would check old payloads against the new consumer before changing this representation. With independently released consumers I would consider a dedicated event DTO as the contract evolves.

I load the current aggregate directly from PostgreSQL. We can delete processed outbox records after the retention period because we never use them to reconstruct an order. In an event-sourced service the event history would have a different responsibility.

## CQRS and Elasticsearch

We’ve been using CQRS since we separated the command that confirms an order from the query that reads it by ID. Both handlers use `OrdersPgRepository`. What changes when a support engineer wants to find that same order by typing “MacBook” into a search box?

| | Confirm the order (command) | Read the order by ID (query) | Search by product (query) |
| --- | --- | --- | --- |
| Handler | [`ConfirmOrderCommandHandler`](src/orders/usecase/commands/confirm_order.rs) | [`GetOrderQueryHandler`](src/orders/usecase/queries/get_order.rs) | [`SearchOrdersQueryHandler`](src/orders/usecase/queries/search_orders.rs) |
| Storage | PostgreSQL | PostgreSQL | Elasticsearch |
| Locks the order row | `FOR UPDATE` | No | No |
| Changes the order | Yes | No | No |
| Writes an outbox event | Yes | No | No |
| Which revision do we see? | The revision we just committed | The committed revision on the primary at the time of the read | The latest revision visible in the index |

Suppose we’ve just confirmed our order at revision 2. A customer who opens the details page can already see `confirmed` while the support engineer may still see `created` at revision 1. Let’s follow both reads, starting with [`GET /api/v1/orders/{order_id}`](src/orders/usecase/queries/get_order.rs).

```rust
pub async fn handle(&self, get_order_query: GetOrderQuery) -> Result<(Order, DeliveryDetails), OrdersError> {
    let order = self.orders_repository.get_order_by_id(get_order_query.order_id).await?.ok_or(OrdersError::NotFound)?;

    let delivery = self.orders_repository.delivery_by_order_id(get_order_query.order_id).await?;

    Ok((order, delivery))
}
```

The [query handler](src/orders/usecase/queries/get_order.rs) reads the order and handles the missing row. The [HTTP controller](src/orders/api/http/controller/queries.rs) combines the order and delivery details in the [`OrderDetails` response](src/orders/api/http/dto/responses.rs). The adapter uses `executor()` for each lookup. Outside a transaction these two reads can use different connections and do not share a snapshot. The [billing status query](src/orders/usecase/queries/get_billing_operation.rs) looks up an operation by both order ID and operation ID.

We can stop here if all we need is a details page. We already have separate commands and queries. I added Elasticsearch so we could search the products customers bought by title, model or description.

The search controller calls a query handler that uses `OrderSearchRepository`. The Kafka consumer updates the index through `OrderProjectionRepository`. I implement both [traits](src/orders/ports/search_repository.rs) for `OrdersElasticsearchRepository`.

<a href="assets/orders-article-index.svg"><img src="assets/orders-article-index.svg" alt="Kafka consumption, decoding, projection, external versioning, offset commit and the independent search query." width="800"></a>

### Elasticsearch index mapping

A support engineer searches for a MacBook costing less than $300. Our order includes $249 headphones and a $1,599 laptop. If we flatten the two positions into unrelated lists of names and prices, this order could match. I use [nested](https://www.elastic.co/docs/reference/elasticsearch/mapping-reference/nested) for `items` and put **all** line predicates inside one nested query. Elasticsearch then checks the price on the same line as the title.

<a href="assets/orders-article-kibana.png"><img src="assets/orders-article-kibana.png" alt="Kibana Dev Tools showing the nested items mapping." width="800"></a>

The complete [index definition](config/elasticsearch/orders.json) uses strict mapping. Here is how I choose the fields.

| Field | Mapping | Example |
| --- | --- | --- |
| `items.title`, `items.model` | `text` and a `keyword` subfield | Search for `MacBook Pr` or filter on the complete title |
| `items.description` | `text` | Find headphones by “noise cancellation” |
| `items.brand`, `items.category`, `items.sku` | `keyword` | Require an exact brand, category or SKU |
| `items.attributes` | `flattened` | Keep different specifications without adding a mapping field per key |
| `items.image_urls` | `keyword` with indexing and doc values disabled | Return the gallery from `_source` |
| Monetary amounts, quantities, version | `long` | Apply an inclusive range in integer cents or units |
| Lifecycle timestamps | `date` | Select a period or order results chronologically |

### Building the order search projection

What do I want to show the support engineer when a search matches one of the MacBooks? The whole order, including the AirPods, the prices at checkout and the status at that revision. We already have all of that in the event. Here’s the [projection](src/orders/domain/order_search_projection.rs) I use.

```rust
use super::Order;
use serde::{Deserialize, Serialize};

/// Commercial snapshot only. Delivery contacts live outside the indexed order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderSearchProjection(pub Order);

impl OrderSearchProjection {
    pub fn order(&self) -> &Order {
        &self.0
    }

    pub fn into_order(self) -> Order {
        self.0
    }
}

impl From<Order> for OrderSearchProjection {
    fn from(order: Order) -> Self {
        Self(order)
    }
}
```

The indexer borrows the order through `order()`. The [HTTP controller](src/orders/api/http/controller/queries.rs) takes ownership through `into_order()` when building a response.

With `#[serde(transparent)]`, Serde writes the inner `Order` directly into `_source`. That saves me from maintaining a second list of fields, but it ties the document to the serialized aggregate. If I rename a field, I have to consider old Kafka messages, the index mapping and documents we’ve already indexed.

Suppose support only needed a short summary with the order number, product titles and order status. I’d give that document its own fields and build it from the validated order. Then I could change the summary without changing the event.

Here is the final revision of the order from the walkthrough. Compare its two items with the direct GET. Both lines retain the checkout prices. The recipient and street address only appear in the detail response.

<a href="assets/orders-article-document.png"><img src="assets/orders-article-document.png" alt="Kibana Console showing both items in the indexed order after the refund." width="800"></a>

The consumer validates the event envelope, key and order before building this projection.

```rust
/// Reject inconsistent envelopes before updating the search projection.
pub(super) fn decode_order_event(kafka_message: &BorrowedMessage<'_>) -> anyhow::Result<OrderSearchProjection> {
    anyhow::ensure!(
        find_kafka_header_by_key(kafka_message, AGGREGATE_TYPE_HEADER).as_deref() == Some(OrderEventType::AGGREGATE_TYPE),
        UNEXPECTED_AGGREGATE_TYPE
    );

    let event_id_header = find_kafka_header_by_key(kafka_message, EVENT_ID_HEADER).context(MISSING_EVENT_ID)?;
    uuid::Uuid::parse_str(&event_id_header).context(INVALID_EVENT_ID)?;

    let order_aggregate: Order = serde_json::from_slice(kafka_message.payload().context(MISSING_ORDER_PAYLOAD)?)?;
    anyhow::ensure!(kafka_message.key() == Some(order_aggregate.id().to_string().as_bytes()), UNEXPECTED_KAFKA_KEY);

    let order_event_type = find_kafka_header_by_key(kafka_message, EVENT_TYPE_HEADER)
        .as_deref()
        .and_then(OrderEventType::from_name)
        .context(UNEXPECTED_EVENT_TYPE)?;
    anyhow::ensure!(order_aggregate.status() == order_event_type.expected_status(), INVALID_ORDER_SNAPSHOT);

    Ok(order_aggregate.into())
}
```

### From a Kafka record to a search document

Now we have a projection. What should the consumer do if it can’t write it? Follow the return value of [`process_message`](src/orders/api/kafka/consumer.rs) back to the receive loop.

```rust
/// Apply the event or route it to retry/DLQ.
async fn process_message(&self, shutdown_token: &CancellationToken, kafka_message: &BorrowedMessage<'_>) -> anyhow::Result<bool> {
    let retry_count = if self.is_retry {
        find_kafka_header_by_key(kafka_message, RETRY_COUNT_HEADER)
            .and_then(|retry_count_header| retry_count_header.parse::<u32>().ok())
            .unwrap_or(1)
            .max(1)
    } else {
        0
    };

    let order_search_projection = match decode_order_event(kafka_message) {
        Ok(order_search_projection) => order_search_projection,
        Err(error) => return self.forward(shutdown_token, kafka_message, &self.config.dlq_topic, &error, retry_count).await,
    };

    if self.is_retry {
        let remaining_retry_delay = self.retry_delay(kafka_message, retry_count);

        tokio::select! {
            biased;
            () = shutdown_token.cancelled() => return Ok(false),
            () = tokio::time::sleep(remaining_retry_delay) => {}
        }
    }

    let index_order_result = tokio::select! {
        biased;
        () = shutdown_token.cancelled() => return Ok(false),
        index_order_result = self.projection_repository.index_order(&order_search_projection) => index_order_result,
    };

    let Err(error) = index_order_result else {
        return Ok(true);
    };

    if retry_count >= self.config.retry_max_attempts {
        return self.forward(shutdown_token, kafka_message, &self.config.dlq_topic, &error, retry_count).await;
    }

    self.forward(shutdown_token, kafka_message, &self.config.retry_topic, &error, retry_count + 1).await
}
```

```rust
/// Commit the offset only after indexing or forwarding the event.
pub async fn run(self, shutdown_token: CancellationToken) -> anyhow::Result<()> {
    loop {
        let receive_result = tokio::select! {
            biased;
            () = shutdown_token.cancelled() => return Ok(()),
            receive_result = self.consumer.recv() => receive_result,
        };

        match receive_result {
            Ok(kafka_message) => {
                if !self.process_message(&shutdown_token, &kafka_message).instrument(message_process_span(&kafka_message)).await? {
                    return Ok(());
                }

                commit_message(&self.consumer, &kafka_message);
            }
            Err(error) => tracing::warn!(%error, "orders Kafka receive failed"),
        }
    }
}
```

`Ok(true)` tells the loop it can commit the source offset. This may mean we indexed the order, or that we handed the record to another topic. If shutdown interrupts the retry delay, the method returns `Ok(false)` and the loop exits before calling `commit_message`. An error from forwarding also leaves that call unreachable.

### What if the messages arrive in the wrong order?

Suppose Elasticsearch is temporarily unavailable when we receive `order.payment_requested` at version 3. We forward the record for retry. A little bit later the index is available and we successfully process `order.paid` at version 4. Now the retry for version 3 arrives.

Without a version check the support engineer would see a pending payment again. In [`index_order`](src/orders/repository/elasticsearch/orders_repository.rs) we use the order ID as the document ID and the order revision as the external version.

```rust
async fn index_order(&self, order_search_projection: &OrderSearchProjection) -> Result<(), OrdersError> {
    let order = order_search_projection.order();
    let document_id = order.id().to_string();

    let index_order_response = self
        .client
        .index(IndexParts::IndexId(&self.index, &document_id))
        .version(order.version().revision())
        .version_type(VersionType::External)
        .body(order_search_projection)
        .send()
        .await
        .map_err(search_error)?;

    let http_status = index_order_response.status_code();
    // An external version conflict means the index already holds this revision or a newer one.
    if http_status.is_success() || http_status == StatusCode::CONFLICT {
        return Ok(());
    }

    Err(search_error(anyhow::anyhow!("index order returned {http_status}")))
}
```

The adapter treats a version conflict as a handled delivery. Replaying version 4 or receiving version 3 after version 4 won’t replace the newer document.

This works because our events carry snapshots. We can build the version 4 document even if we have never seen versions 1 to 3. If an event contained only a delta, for example “add one more item”, skipping older messages could give us a completely different result.

The [consumer](src/orders/api/kafka/consumer.rs) sends malformed events to a dead-letter topic. That includes valid JSON with an impossible order history, such as a confirmed order without `confirmed_at`. Indexing failures go through a retry topic with bounded exponential backoff and eventually reach the dead-letter topic when attempts are exhausted. When forwarding, we wait for broker confirmation before allowing the source offset to be committed. A crash between those steps can still produce a duplicate.

The dead-letter topic can reject a message too. In a [container test](tests/container/service_lifecycle.rs) I set its size limit below the size of the original record. The consumer logs the source topic, partition, offset and destination. It leaves the offset uncommitted, and Orders shuts down with an error. When another consumer joins the same group, it receives the record again.

This is an operational choice with a real cost. An automatic restart can put the whole instance into a restart loop until we correct the limit. The same policy applies to an invalid destination topic or denied topic authorization. Temporary delivery failures use exponential backoff with jitter.

This explains the two answers we saw earlier. I use the direct lookup for a customer waiting for confirmation. For product search I can live with the delay between committing revision 2 and seeing it in the index.

One more operational detail. If we enable search six months later and Kafka only has last week’s records, replaying the topic won’t recreate orders which haven’t changed during that week. We need enough retained snapshots or a backfill from the source of truth. The example doesn’t automatically reconstruct missing history from PostgreSQL.

### Searching for the order

To see what Elasticsearch has indexed, I open **Discover** in Kibana and select the **Orders** data view. To follow along, create a data view with `orders-*` as the index pattern and `created_at` as the timestamp field. Choose a time range that includes your order, then expand its row.

In this example, two orders were created in the last 15 minutes. The selected document in `orders-v1` shows when the customer confirmed the order, when the payment went through and when the order was completed. Open the **JSON** tab to see the full document.

<a href="assets/orders-article-kibana-discover.png"><img src="assets/orders-article-kibana-discover.png" alt="Kibana Discover lists two orders and shows the confirmation, payment and completion times for the selected order." width="800"></a>

Both endpoints search across customers unless we supply `customer_id`. They share [validation](src/orders/usecase/queries/search_orders.rs) and [query construction](src/orders/repository/elasticsearch/orders_repository.rs). Text matches a phrase prefix in the title, description or model. The exact filters and ranges must also match. Each hit returns the entire order including unmatched lines.

Here is the filter that [`search_body`](src/orders/repository/elasticsearch/orders_repository.rs) builds for paid orders containing a MacBook from Apple priced at least $1,000.

```json
{
  "query": {
    "bool": {
      "filter": [
        { "term": { "status": "paid" } },
        { "nested": {
          "path": "items",
          "query": {
            "bool": {
              "filter": [
                { "term": { "items.brand": "Apple" } },
                { "range": { "items.unit_price": { "gte": 100000 } } },
                { "multi_match": {
                  "query": "MacBook",
                  "fields": ["items.title", "items.description", "items.model"],
                  "type": "phrase_prefix"
                }}
              ]
            }
          }
        }}
      ]
    }
  }
}
```

### Cursor pagination for a continuous list

Imagine a support engineer scrolling through thousands of orders. Each click on “Load more” asks for the rows immediately after the last visible order. With `GET /api/v1/orders/search?query=MacBook&limit=20` I request 21 hits, display 20 and return `next_cursor` only if the extra hit exists. The client sends that token unchanged as `cursor` with the same filters, limit and sort.

```rust
pub async fn cursor(&self, mut filters: SearchOrdersQuery) -> Result<(Vec<OrderSearchProjection>, Option<String>), OrdersError> {
    let limit = filters.validate_and_normalize(self.max_limit)?;

    let mut matches = self.repository.search_orders(&filters, limit + 1).await?.orders;

    let next_cursor = if matches.len() > limit as usize {
        matches.truncate(limit as usize);

        matches.last().map(|last_projection| filters.encode(last_projection.order())).transpose()?
    } else {
        None
    };

    Ok((matches, next_cursor))
}
```

The cursor carries the last visible timestamp in milliseconds, the order UUID and a fingerprint of the query. The UUID breaks ties when two orders share a timestamp. Here is the paging fragment for the next Elasticsearch request.

```json
{
  "size": 21,
  "track_total_hits": false,
  "sort": [{"created_at": "desc"}, {"id": "asc"}],
  "search_after": [1797682112745, "01a28e34-28e9-75e6-807c-c3373d13a62a"]
}
```

This avoids collecting every previous page. The response has no total count. A null cursor means the list has ended.

### Numbered pages for an administrative table

An operator wants page three and an exact count for a page selector. With `GET /api/v1/orders/search/page?query=MacBook&page=3&limit=20` the adapter skips 40 matches and returns at most 20. Page numbers start at one.

```json
{
  "from": 40,
  "size": 20,
  "track_total_hits": true,
  "sort": [{"created_at": "desc"}, {"id": "asc"}]
}
```

The response contains `orders`, `page` and `total`. An empty page can still have a positive total. Counting every match and collecting skipped hits costs more as the offset grows. The service rejects requests past the 10,000-hit window with HTTP 400.

| User action | Cursor | Numbered page |
| --- | --- | --- |
| Load the next 20 orders | Send the last token | Increment the page number |
| Jump directly to page 50 | Requires preceding tokens | Request page 50 |
| Show the number of matches | Unavailable | Exact total |
| Traverse a large result set | Suitable for sequential reads | Limited by the result window |

Both methods read a live index. An update between requests can move a hit, particularly when sorting by `updated_at`. A tie-breaker alone cannot freeze the results. For a consistent export, Elasticsearch supports [point in time with search_after](https://www.elastic.co/docs/reference/elasticsearch/rest-apis/paginate-search-results). This demo keeps no PIT open.

See the [filter reference](documentation/elasticsearch.md) and the [pagination walkthrough](#search-the-index).

## Payments and refunds

In `CreateOrderCommandHandler` we call Catalog directly. For Billing I use a different approach. I save the operation in PostgreSQL and return its URL to the client. A separate Tokio task calls the Billing microservice.

<a href="assets/orders-article-billing.svg"><img src="assets/orders-article-billing.svg" alt="The HTTP handler commits the payment request, then the billing reconciler claims it and calls the provider." width="800"></a>

Here is the successful path when Billing has no record of the operation yet. The lookup and the submission both happen outside the transactions used to claim and settle the operation.

Here is the implementation of [PayOrderCommandHandler::handle](src/orders/usecase/commands/pay_order.rs).

```rust
/// Queues the full payment and records the pending order state and event in one transaction.
#[tracing::instrument(name = "OrdersUseCase.pay_order", skip_all, fields(order_id = %pay_order_command.order_id))]
#[transaction_context]
pub async fn handle(&self, pay_order_command: PayOrderCommand) -> Result<BillingOperation, OrdersError> {
    let tx = self.db_pool.start_transaction().await?;

    let Some(mut order) = self.orders_repository.get_order_by_id_for_update(pay_order_command.order_id).await? else {
        tx.rollback().await?;

        return Err(OrdersError::NotFound);
    };

    if let Err(error) = order.request_payment() {
        tx.rollback().await?;

        return Err(error.into());
    }

    let payment_operation = BillingOperation::payment(&order);

    self.billing_repository.insert_billing_operation(&payment_operation).await?;

    self.orders_repository.update_order_status_by_id(&order).await?;

    self.outbox_repository.create_outbox_event(&OrderOutboxEvent::payment_requested(&order)?).await?;

    tx.commit().await?;

    Ok(payment_operation)
}
```

The first difference from confirmation is the return type. We return a `BillingOperation`. The HTTP handler responds with `202 Accepted` and a `Location` header. The client can follow that URL to see whether this particular attempt succeeded, was declined or is still pending.

Here’s how [`commands::pay_order`](src/orders/api/http/controller/commands.rs) passes the accepted operation back to the client.

```rust
/// Start a payment.
///
/// Move a confirmed order to `payment_pending` and queue payment for its full amount. Send an
/// empty body. Poll `Location` for the latest billing status.
#[utoipa::path(
    post, path = "/api/v1/orders/{order_id}/pay",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order to pay."),
    ),
    responses(
        (status = 202, description = "Payment accepted for asynchronous processing.", body = BillingOperation,
            headers(("Location" = String, description = "Relative URL for checking the payment status."))),
        (status = 400, description = "Invalid order ID or a non-empty request body.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 409, description = "Only confirmed orders can be paid.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.pay_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn pay_order(
    State(pay_order_command_handler): State<Arc<PayOrderCommandHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
    _: EmptyBody,
) -> Result<Response, OrdersError> {
    let payment_operation = pay_order_command_handler.handle(PayOrderCommand { order_id: order_id.into() }).await?;

    Ok(billing_accepted(payment_operation.into()))
}
```

I use [`billing_accepted`](src/orders/api/http/dto/responses.rs) for both payments and refunds. The URL includes both IDs so the client can check a particular attempt.

```rust
/// Returns the link to the accepted payment or refund transaction.
pub(in crate::orders::api::http) fn billing_accepted(billing_operation_dto: BillingOperation) -> Response {
    let billing_operation_location = format!("{ORDERS_PATH}/{}/operations/{}", billing_operation_dto.order_id, billing_operation_dto.id);

    (
        StatusCode::ACCEPTED,
        [(header::LOCATION, billing_operation_location)],
        Json(billing_operation_dto),
    )
        .into_response()
}
```

At this point the order is in `payment_pending`. The operation has an ID, the amount, the currency and a reference to the order revision for which we requested payment. All this information is already in PostgreSQL. We also saved an `order.payment_requested` event.

The [billing worker](src/orders/worker/billing_worker.rs) reads pending operations from PostgreSQL. The Kafka consumer updates search. I keep those paths separate so that a backlog in the search index has no bearing on whether a customer gets charged.

### How workers share pending operations

Here’s [`BillingWorker::run`](src/orders/worker/billing_worker.rs). Look at what happens when our first payment needs another status check and there are ten more orders waiting.

```rust
/// Drain pending operations and pause when idle or after an error.
pub async fn run(self, shutdown_token: CancellationToken) {
    loop {
        let reconciliation_result = tokio::select! {
            biased;
            () = shutdown_token.cancelled() => return,
            reconciliation_result = self.reconciler.reconcile_next_pending_billing_operation() => reconciliation_result,
        };

        let (outcome_label, should_wait) = match reconciliation_result {
            Ok(BillingReconciliation::Idle) => (IDLE_OUTCOME, true),
            Ok(BillingReconciliation::Rescheduled) => (RESCHEDULED_OUTCOME, false),
            Ok(BillingReconciliation::Settled) => (SETTLED_OUTCOME, false),
            Ok(BillingReconciliation::Superseded) => (SUPERSEDED_OUTCOME, false),
            Err(error) => {
                tracing::error!(error = ?error, "billing reconciliation failed");
                (ERROR_OUTCOME, true)
            }
        };

        if outcome_label != IDLE_OUTCOME {
            self.outcomes.with_label_values(&[outcome_label]).inc();
        }

        if should_wait {
            tokio::select! {
                biased;
                () = shutdown_token.cancelled() => return,
                () = tokio::time::sleep(self.interval) => {}
            }
        }
    }
}
```

After `Rescheduled` we can immediately pick up another operation. PostgreSQL records when the first one becomes eligible again. Sleeping here after every pending payment would also delay all the unrelated orders. The worker pauses when it runs out of due work or hits an error.

In [`BillingReconciler::reconcile_next_pending_billing_operation`](src/orders/usecase/billing/reconcile_billing_operation.rs) we decide what to do with the operation we picked up.

```rust
/// Reconcile one due payment or refund with the provider. Return Idle if none is ready.
/// Retry an unknown outcome later and apply a final result only to the matching order revision.
#[tracing::instrument(name = "OrdersUseCase.reconcile_billing_operation", skip_all)]
#[transaction_context]
pub async fn reconcile_next_pending_billing_operation(&self) -> Result<BillingReconciliation, OrdersError> {
    let Some(claimed_billing_operation) = self.claim_next_pending_billing_operation().await? else {
        return Ok(BillingReconciliation::Idle);
    };

    let billing_status = match self.get_billing_status_or_submit_operation(&claimed_billing_operation.operation).await {
        Ok(billing_status) => billing_status,
        Err(error) => {
            tracing::warn!(operation_id = %claimed_billing_operation.operation.id(), error = ?error, "billing outcome unknown");
            BillingStatus::Pending
        }
    };

    match billing_status {
        BillingStatus::Pending => self.reschedule_billing_operation(claimed_billing_operation).await,
        BillingStatus::Succeeded | BillingStatus::Declined => self.settle_billing_operation(claimed_billing_operation, billing_status).await,
    }
}
```

Before contacting Billing we need temporary ownership of one operation. In [`CLAIM_NEXT_PENDING_BILLING_OPERATION_SQL`](src/orders/repository/postgres/queries.rs) I use a single update to choose the next available operation and record who claimed it.

```sql
UPDATE billing_operations
SET lock_id = $1,
    locked_until = now() + $2::bigint * interval '1 millisecond'
WHERE id = (
    SELECT id
    FROM billing_operations
    WHERE status = 'pending'
      AND next_check_at <= now()
      AND (locked_until IS NULL OR locked_until <= now())
    ORDER BY next_check_at, id
    LIMIT 1
    FOR UPDATE SKIP LOCKED
)
RETURNING id, order_id, kind, status,
          payment_id, amount, currency, order_version
```

What if another worker has already taken the last available row? In [`claim_next_pending_billing_operation`](src/orders/repository/postgres/billing_repository.rs), `query_opt` lets us return `Ok(None)` when the statement updates no rows.

```rust
async fn claim_next_pending_billing_operation(&self, lock_id: Uuid, lock_ms: i64) -> Result<Option<BillingOperation>, OrdersError> {
    let executor = self.db_pool.transaction_executor()?;

    let Some(row) = executor.query_opt(CLAIM_NEXT_PENDING_BILLING_OPERATION_SQL, &[&lock_id, &lock_ms]).await? else {
        return Ok(None);
    };

    let operation_id = row.try_get::<_, Uuid>(ID_COLUMN)?.into();

    BillingOperation::try_from(&row).map(Some).map_err(|cause| {
        if cause.is::<OrderError>() {
            return OrdersError::InvalidStoredBillingOperation { operation_id, cause };
        }

        OrdersError::internal(cause)
    })
}
```

Let’s see how [`claim_next_pending_billing_operation`](src/orders/usecase/billing/reconcile_billing_operation.rs) uses that result. Pay attention to the difference between an invalid order snapshot and an error reading the database.

```rust
/// Claim one due operation and validate its order before contacting the provider.
async fn claim_next_pending_billing_operation(&self) -> Result<Option<ClaimedBillingOperation>, OrdersError> {
    let lock_id = Uuid::now_v7();

    let tx = self.db_pool.start_transaction().await?;

    let billing_operation = match self.billing_repository.claim_next_pending_billing_operation(lock_id, self.lock_ms).await {
        Ok(Some(operation)) => operation,
        Ok(None) => {
            tx.rollback().await?;

            return Ok(None);
        }
        Err(error @ OrdersError::InvalidStoredBillingOperation { operation_id, .. }) => {
            self.billing_repository.pause_billing_operation(operation_id, lock_id).await?;

            tx.commit().await?;

            tracing::error!(%operation_id, error = ?error, "{MANUAL_RECONCILIATION_MESSAGE}");
            return Err(error);
        }
        Err(error) => return Err(error),
    };

    // Distinguish inconsistent order data from database failures that should release the claim.
    let validation = match self.orders_repository.get_order_by_id(billing_operation.order_id()).await {
        Ok(Some(order)) => order.validate_billing_operation(&billing_operation).map_err(OrdersError::from),
        Ok(None) => {
            tx.rollback().await?;

            return Err(OrdersError::NotFound);
        }
        Err(error @ OrdersError::InvalidStoredOrder(_)) => Err(error),
        Err(error) => return Err(error),
    };

    // Quarantine invalid snapshots without blocking later payments. Database failures roll back the claim.
    if let Err(error) = validation {
        self.billing_repository.pause_billing_operation(billing_operation.id(), lock_id).await?;

        tx.commit().await?;

        tracing::error!(operation_id = %billing_operation.id(), order_id = %billing_operation.order_id(), error = ?error, "{MANUAL_RECONCILIATION_MESSAGE}");
        return Err(error);
    }

    // Release the row lock before contacting the provider.
    tx.commit().await?;

    Ok(Some(ClaimedBillingOperation {
        operation: billing_operation,
        lock_id,
    }))
}
```

Imagine two workers reaching the same queue. While one transaction holds a row lock, the other worker skips that row and can pick the next due payment. After commit, the row lock is gone. The `locked_until` condition now keeps that payment out of the next worker’s selection until the claim expires.

If the stored operation has an invalid revision, the repository returns its ID with the error. The reconciler pauses that operation and commits the pause so the next worker can reach another payment. A database error rolls the claim back.

The reconciler checks the order against the operation and commits the claim before making an HTTP request. This releases the row lock and returns the connection to the pool. The stored claim remains visible to other workers. If the process exits, another worker can take over once `locked_until` expires. An empty poll rolls back explicitly so the next attempt can reuse the connection.

There’s a subtle race here. Worker A may pause long enough for worker B to take over. When A resumes, it still has the same operation ID, but its `lock_id` is out of date.

Here are the two statements that use the claim ID. The first one, [`FINISH_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL`](src/orders/repository/postgres/queries.rs), records a final answer from Billing.

```sql
UPDATE billing_operations
SET status = $3, lock_id = NULL, locked_until = NULL
WHERE id = $1 AND lock_id = $2 AND status = 'pending'
```

If we still need to check with Billing, [`RESCHEDULE_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL`](src/orders/repository/postgres/queries.rs) schedules another attempt.

```sql
UPDATE billing_operations
SET next_check_at = now() + $3::bigint * interval '1 millisecond',
    lock_id = NULL, locked_until = NULL
WHERE id = $1 AND lock_id = $2 AND status = 'pending'
```

In [`reschedule_billing_operation`](src/orders/usecase/billing/reconcile_billing_operation.rs), the repository tells us whether the update actually changed a row.

```rust
/// Defer the next attempt only if this worker still owns the claim.
async fn reschedule_billing_operation(&self, claimed_billing_operation: ClaimedBillingOperation) -> Result<BillingReconciliation, OrdersError> {
    let tx = self.db_pool.start_transaction().await?;

    let billing_operation_updated = self
        .billing_repository
        .reschedule_billing_operation_by_id_and_lock_id(claimed_billing_operation.operation.id(), claimed_billing_operation.lock_id, self.retry_ms)
        .await?;
    if !billing_operation_updated {
        tx.rollback().await?;

        return Ok(BillingReconciliation::Superseded);
    }

    tx.commit().await?;

    Ok(BillingReconciliation::Rescheduled)
}
```

If the conditional UPDATE changes zero rows, the reconciler reports `Superseded`. The old worker can no longer overwrite the new worker’s schedule or final result. That check protects PostgreSQL. We still need a separate guarantee for any request already sent to Billing.

### A timeout is an unknown outcome

If the first request reached Billing but we lost the reply, what will we send next? I start with [`get_billing_status_or_submit_operation`](src/orders/usecase/billing/reconcile_billing_operation.rs) when integrating a new provider.

```rust
/// Submit the operation only when the provider has no record of its ID.
async fn get_billing_status_or_submit_operation(&self, billing_operation: &BillingOperation) -> Result<BillingStatus, OrdersError> {
    match self.billing_client.get_operation_status(billing_operation.id()).await? {
        Some(billing_status) => Ok(billing_status),
        None => self.billing_client.submit_operation(billing_operation).await,
    }
}
```

We first call `GET /operations/{id}`. If the provider knows the operation, we use the returned status. If it reports that the operation doesn’t exist, we submit it with `PUT /operations/{id}` using the same operation ID. A failed lookup propagates an error. It doesn’t give us permission to make a new charge.

Let’s look at the two calls in the HTTP adapter. The important line in [`get_operation_status`](src/orders/client/billing_client.rs) is the check before `error_for_status`.

```rust
#[tracing::instrument(name = "BillingClient.get_operation_status", skip_all, fields(operation_id = %billing_operation_id))]
async fn get_operation_status(&self, billing_operation_id: BillingOperationId) -> Result<Option<BillingStatus>, OrdersError> {
    let billing_http_response = self
        .http_client
        .get(self.operation_url(billing_operation_id)?)
        .send()
        .await
        .map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

    if billing_http_response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }

    let validated_billing_response = billing_http_response.error_for_status().map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

    let billing_response_dto: BillingOperationResponse =
        validated_billing_response.json().await.map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

    Ok(Some(billing_response_dto.status))
}
```

For this provider, only a `404` maps to `Ok(None)`. A connection error or an unreadable response leaves us without an answer. Now compare the URL in that lookup with the one in [`submit_operation`](src/orders/client/billing_client.rs).

```rust
#[tracing::instrument(name = "BillingClient.submit_operation", skip_all, fields(operation_id = %billing_operation.id()))]
async fn submit_operation(&self, billing_operation: &BillingOperation) -> Result<BillingStatus, OrdersError> {
    let submit_billing_request_dto = SubmitBillingOperationRequest {
        order_id: billing_operation.order_id(),
        kind: billing_operation.kind(),
        payment_id: billing_operation.payment_id(),
        amount: billing_operation.amount().cents(),
        currency: billing_operation.currency().as_str(),
    };

    let billing_http_response = self
        .http_client
        .put(self.operation_url(billing_operation.id())?)
        .json(&submit_billing_request_dto)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

    let billing_response_dto: BillingOperationResponse =
        billing_http_response.json().await.map_err(|error| OrdersError::dependency(BILLING_SERVICE, error))?;

    Ok(billing_response_dto.status)
}
```

We already chose the operation ID when we accepted the request. The worker can reconstruct the same URL from the stored operation after a restart. For a refund, the body carries another ID, `payment_id`, which identifies the original charge. The refund itself has its own operation ID.

<a href="assets/orders-article-payment.svg"><img src="assets/orders-article-payment.svg" alt="The worker submits operation P, loses the response, checks the same operation on a later pass and commits the successful result without another charge." width="800"></a>

Suppose Billing successfully charged our customer and the connection closed before we received a response. We log the error and reschedule the operation. On the next pass, possibly in a different process, the GET returns `succeeded`. We can now finish the payment locally.

If Billing is still processing the operation, we leave it pending. If Billing explicitly declines it, the order goes back to `confirmed`. A timeout and a decline have very different meanings to the customer.

There is an important assumption here. **Billing has to recognize repeated submissions with the same operation ID as the same operation.** Two workers can both observe that an operation is missing. A GET followed by a PUT can’t prevent that race on its own. Before integrating with a real provider I would check how it handles concurrent submissions, how long it remembers the ID and how we can look up an ambiguous result.

In the sample configuration the worker polls for work every 200 ms when idle, schedules another check after 1.5 seconds and claims work for 10 seconds. The Billing client has a 1-second timeout per request. A pass can involve both a lookup and a submission. There is room for both in the claim window under normal conditions, but a long process pause can still outlive it. This is why the checks we discussed above matter even with quite conservative timeouts.

### Why the order revision matters

Let’s consider one more case. The first payment is declined and the customer tries again. Here is the history of our order.

| Version | Status | What happened |
| --- | --- | --- |
| 1 | `created` | We placed the order |
| 2 | `confirmed` | We confirmed it |
| 3 | `payment_pending` | Payment A was requested |
| 4 | `confirmed` | Payment A was declined |
| 5 | `payment_pending` | Payment B was requested |
| 6 | `paid` | Payment B succeeded |

At version 5 the order ID and status are exactly what payment A expects. A late success for A could therefore mark the order paid while B is in progress. The two attempts differ in the revision they were created for.

I keep this check in [`validate_billing_operation`](src/orders/domain/order.rs) so the same rules apply before submission and when we settle the operation.

```rust
/// Verify that the pending operation still matches the order before submitting or settling it.
pub(crate) fn validate_billing_operation(&self, billing_operation: &BillingOperation) -> Result<(), OrderError> {
    // Reject operations for another order or an earlier revision.
    if billing_operation.order_id() != self.id() || billing_operation.order_version() != Some(self.version()) {
        return Err(OrderError::StaleBillingOperation);
    }

    // Payments and refunds must cover the full order total in its original currency.
    if billing_operation.amount() != self.total() || billing_operation.currency() != self.currency() {
        return Err(OrderError::InvalidSnapshot);
    }

    let expected_billing_kind = match self.status() {
        OrderStatus::PaymentPending => BillingKind::Payment,
        OrderStatus::RefundPending => BillingKind::Refund,
        _ => return Err(OrderError::InvalidTransition),
    };

    // Only the pending operation expected by the current order state can be processed.
    if billing_operation.kind() != expected_billing_kind || billing_operation.status() != BillingStatus::Pending {
        return Err(OrderError::InvalidTransition);
    }

    Ok(())
}
```

Here is where [`Order::settle_billing`](src/orders/domain/order.rs) applies the final answer to the order and chooses the event for this revision.

```rust
/// Apply a final provider outcome and return the event for the resulting order state.
pub fn settle_billing(&mut self, billing_operation: &BillingOperation, billing_status: BillingStatus) -> Result<OrderEventType, OrderError> {
    self.validate_billing_operation(billing_operation)?;

    let billing_settlement_event = self.status().settle(billing_operation.kind(), billing_status)?;

    self.apply_status(billing_settlement_event.expected_status())?;

    Ok(billing_settlement_event)
}
```

I use [OrderStatus::settle](src/orders/domain/order_status.rs) to map the current status, operation kind and provider response to one of four events.

```rust
/// Only a final outcome for the pending operation can change the order.
pub(super) fn settle(self, billing_kind: BillingKind, billing_status: BillingStatus) -> Result<OrderEventType, OrderError> {
    match (self, billing_kind, billing_status) {
        (Self::PaymentPending, BillingKind::Payment, BillingStatus::Succeeded) => Ok(OrderEventType::Paid),
        (Self::PaymentPending, BillingKind::Payment, BillingStatus::Declined) => Ok(OrderEventType::PaymentDeclined),
        (Self::RefundPending, BillingKind::Refund, BillingStatus::Succeeded) => Ok(OrderEventType::Cancelled),
        (Self::RefundPending, BillingKind::Refund, BillingStatus::Declined) => Ok(OrderEventType::RefundDeclined),
        _ => Err(OrderError::InvalidTransition),
    }
}
```

For example, when Billing declines a refund we store `RefundDeclined` and the order goes back to `paid`. This is another example where we have two different events for the same resulting status.

Now let’s go back to [`BillingReconciler::settle_billing_operation`](src/orders/usecase/billing/reconcile_billing_operation.rs). There are two calls to `commit` here. What gets stored in each case?

```rust
/// Record the final outcome and update the order and outbox while the claim still belongs to this worker.
async fn settle_billing_operation(
    &self,
    claimed_billing_operation: ClaimedBillingOperation,
    billing_status: BillingStatus,
) -> Result<BillingReconciliation, OrdersError> {
    let billing_operation = claimed_billing_operation.operation;

    let tx = self.db_pool.start_transaction().await?;

    let Some(mut order) = self.orders_repository.get_order_by_id_for_update(billing_operation.order_id()).await? else {
        tx.rollback().await?;

        return Err(OrdersError::NotFound);
    };

    let billing_operation_updated = self
        .billing_repository
        .finish_billing_operation_by_id_and_lock_id(billing_operation.id(), claimed_billing_operation.lock_id, billing_status)
        .await?;
    if !billing_operation_updated {
        tx.rollback().await?;

        return Ok(BillingReconciliation::Superseded);
    }

    let billing_settlement_event = match order.settle_billing(&billing_operation, billing_status) {
        Ok(billing_settlement_event) => billing_settlement_event,
        Err(error) => {
            // Keep the provider's final outcome without applying it to a different revision.
            tx.commit().await?;

            tracing::error!(operation_id = %billing_operation.id(), order_id = %order.id(), status = ?billing_status, %error, "billing result requires manual reconciliation");
            return Err(error.into());
        }
    };

    self.orders_repository.update_order_status_by_id(&order).await?;

    let new_outbox_event = OrderOutboxEvent::from_event_type(&order, billing_settlement_event)?;

    self.outbox_repository.create_outbox_event(&new_outbox_event).await?;

    tx.commit().await?;

    tracing::info!(operation_id = %billing_operation.id(), order_id = %order.id(), status = ?billing_status, "billing operation settled");

    Ok(BillingReconciliation::Settled)
}
```

We support full charges and full refunds. The amount and currency on the operation must match the order. The current status also tells us whether we should be waiting for a payment or a refund.

The revision check rejects A’s result at version 5 because it belongs to version 3. I find this example particularly useful when deciding whether a status enum gives me enough information to handle retries.

There are two places where we need this check. If we discover a stale operation before contacting Billing, we pause it for manual reconciliation. If we already have a final result from the provider, throwing it away would be a very bad idea. In that case the settlement code records the provider’s result, commits it and logs the mismatch without changing the order or emitting an order transition. Somebody has to investigate the discrepancy.

There is another case worth testing. Let’s say we can read the row, but the prices in its snapshot no longer add up to the stored total. Rolling back the claim leaves the very same operation at the front of the queue. We pause it for investigation so the worker can pick up the next customer’s payment. A temporary database error still rolls back the claim.

For the usual successful case we lock the order, finish the operation under the current claim, apply the result to the aggregate and save the order and its event in one transaction.

Each identifier answers a different question. I keep these distinctions in mind when reviewing a new workflow.

| Question | What we check |
| --- | --- |
| Which payment should Billing look up or process? | Billing operation ID |
| Is this worker still allowed to finish the operation locally? | Claim ID |
| Is this result applicable to the current order? | Order ID, revision, kind, state, amount and currency |

### Cancelling a paid order

If the customer tries to cancel while payment is pending, the API returns `409 Conflict`. Once payment succeeds, the same request starts a full refund. We look up the successful payment and include its ID in the new refund operation. The refund has its own operation ID.

The [cancellation command](src/orders/usecase/commands/cancel_order.rs) returns `CancelOrderResult::Cancelled` or `CancelOrderResult::RefundRequested`. The HTTP handler can now return `200` with a cancelled order or `202` with a refund operation. No second lookup is needed to guess what the command did.

In [`CancelOrderCommandHandler::handle`](src/orders/usecase/commands/cancel_order.rs) the domain chooses the event before we decide whether to create a refund.

```rust
/// Cancels unpaid orders immediately or queues a full refund and returns the pending operation.
#[tracing::instrument(name = "OrdersUseCase.cancel_order", skip_all, fields(order_id = %cancel_order_command.order_id))]
#[transaction_context]
pub async fn handle(&self, cancel_order_command: CancelOrderCommand) -> Result<CancelOrderResult, OrdersError> {
    let tx = self.db_pool.start_transaction().await?;

    let Some(mut order) = self.orders_repository.get_order_by_id_for_update(cancel_order_command.order_id).await? else {
        tx.rollback().await?;

        return Err(OrdersError::NotFound);
    };

    let cancellation_event = match order.cancel() {
        Ok(event) => event,
        Err(error) => {
            tx.rollback().await?;

            return Err(error.into());
        }
    };

    self.orders_repository.update_order_status_by_id(&order).await?;

    self.outbox_repository.create_outbox_event(&OrderOutboxEvent::from_event_type(&order, cancellation_event)?).await?;

    let cancel_order_result = if cancellation_event == OrderEventType::RefundRequested {
        let refund_operation = self.request_refund(&order).await?;

        CancelOrderResult::RefundRequested(refund_operation)
    } else {
        CancelOrderResult::Cancelled(order)
    };

    tx.commit().await?;

    Ok(cancel_order_result)
}
```

The helper [`request_refund`](src/orders/usecase/commands/cancel_order.rs) runs inside the caller’s transaction. If we can’t find the successful payment, the change to the order and its outbox event roll back together. The [missing payment message](src/orders/usecase/commands/constants.rs) helps us identify that inconsistency.

```rust
/// Link the refund to the successful payment in the same transaction as the cancellation request.
async fn request_refund(&self, order: &Order) -> Result<BillingOperation, OrdersError> {
    let payment_id = self
        .billing_repository
        .get_successful_payment_id_by_order_id(order.id())
        .await?
        .ok_or_else(|| OrdersError::internal(anyhow::anyhow!(MISSING_SUCCESSFUL_PAYMENT)))?;

    let refund_operation = BillingOperation::refund(order, payment_id);

    self.billing_repository.insert_billing_operation(&refund_operation).await?;

    Ok(refund_operation)
}
```

Back in [`commands::cancel_order`](src/orders/api/http/controller/commands.rs), matching on the result tells us which response to build.

```rust
/// Cancel an order.
///
/// Cancel a created or confirmed order immediately. For a paid order, move it to
/// `refund_pending` and queue a full refund. Poll `Location` for the refund status.
/// Send an empty body.
#[utoipa::path(
    post, path = "/api/v1/orders/{order_id}/cancel",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order to cancel."),
    ),
    responses(
        (status = 200, description = "Created or confirmed order cancelled immediately.", body = Order),
        (status = 202, description = "Full refund of the paid order accepted for asynchronous processing.", body = BillingOperation,
            headers(("Location" = String, description = "Relative URL for checking the refund status."))),
        (status = 400, description = "Invalid order ID or a non-empty request body.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 409, description = "Only created, confirmed, or paid orders can be cancelled.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.cancel_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn cancel_order(
    State(cancel_order_command_handler): State<Arc<CancelOrderCommandHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
    _: EmptyBody,
) -> Result<Response, OrdersError> {
    match cancel_order_command_handler.handle(CancelOrderCommand { order_id: order_id.into() }).await? {
        CancelOrderResult::Cancelled(order_aggregate) => Ok(Json(Order::from(order_aggregate)).into_response()),
        CancelOrderResult::RefundRequested(refund_operation) => Ok(billing_accepted(refund_operation.into())),
    }
}
```

Both operations use the same reconciliation code. While the refund is pending, the client can poll its own operation URL. Success moves the order to `cancelled` and a decline restores `paid`.

### What happens if the customer clicks Pay again?

Let’s go back to the customer who paid for the two MacBooks and the AirPods. Billing charged the card, but our worker never received the reply. What happens if the customer clicks Pay just as the worker is about to try again?

| What happened? | What does Orders do? |
| --- | --- |
| Two payment requests reach us while the order is `confirmed`. | The first to lock and commit gets `202 Accepted`. While the payment is pending, the other gets `409 Conflict`. |
| Billing charged the customer and we lost the reply. | The worker looks up the original operation ID. If Billing reports success, we mark the order as paid. |
| Orders restarts before we know the outcome. | A worker can pick up the pending operation when it’s due and any previous claim has expired. It uses the same ID. |
| Billing declined the payment. | Once we’ve moved the order back to `confirmed`, the customer can start a new attempt with a new operation ID. |
| The order is already `paid`. | Another `POST /api/v1/orders/{order_id}/pay` gets `409 Conflict`. We create no payment operation. |
| A late result for payment A arrives while payment B is pending in [our earlier example](#why-the-order-revision-matters). | The order is now at revision 5. A’s result belongs to revision 3 and can’t mark the order as paid. |

The customer’s click asks Orders to **start a payment**. While the order is `payment_pending`, Orders rejects that request with `409 Conflict`. The client can follow the `Location` from the first `202` response to check the original payment.

The worker is trying to **find out what happened to the existing payment**. If the worker has to submit the operation again, we rely on [Billing recognizing the same operation ID](#a-timeout-is-an-unknown-outcome).

## Observability

### Distributed tracing with Jaeger

Here is the trace I got for `POST /api/v1/orders` running the application locally with OpenTelemetry enabled. The Compose service sampled this request with the default sampling ratio of 0.1.

<a href="assets/orders-article-trace.png"><img src="assets/orders-article-trace.png" alt="Jaeger timeline from POST /api/v1/orders through Catalog, outbox, Kafka publication and processing to index_order." width="850"></a>

The whole trace took **62.7 ms** and the HTTP request took **2.0 ms**. If you expand the trace you can see `OrdersController.create_order`, `OrdersUseCase.create_order`, `CatalogClient.lookup_products` and `OutboxRepository.create_outbox_event`. On the right we have `orders.events.v1 publish`, `orders.events.v1 process` and `OrderSearchRepository.index_order`.

An important detail here is how we get these spans in the same trace. The publisher runs in another task and can even run in another instance. In this trace the HTTP request had already finished when the publisher selected the record.

1. In `OutboxPgRepository::create_outbox_event` I call [current_trace_context](src/infra/observability.rs) and save the W3C trace context in PostgreSQL together with the event.
2. In [enqueue_outbox_event](src/outbox/publisher/kafka_outbox_publisher.rs) I restore the parent context from this column, create the producer span and add its context to the Kafka headers.
3. In the consumer I read these headers and set the parent of the processing span. Here is the [method](src/infra/kafka/consumer.rs) used by `OrdersEventsConsumer::run`.

```rust
/// Continue the producer trace while processing the record.
pub fn message_process_span(kafka_message: &BorrowedMessage<'_>) -> tracing::Span {
    let consumer_span = tracing::info_span!(
        "KafkaConsumer.process_message",
        otel.name = format!("{} process", kafka_message.topic()),
        otel.kind = "consumer",
        messaging.system = "kafka",
        messaging.destination.name = kafka_message.topic(),
        messaging.kafka.partition = kafka_message.partition(),
        messaging.kafka.offset = kafka_message.offset(),
        event_id = find_kafka_header_by_key(kafka_message, EVENT_ID_HEADER).as_deref(),
        retry_count = find_kafka_header_by_key(kafka_message, RETRY_COUNT_HEADER).as_deref(),
    );

    #[expect(clippy::let_underscore_must_use, reason = "Trace propagation failure must not interrupt Kafka consumption")]
    let _ = consumer_span.set_parent(extract_trace_context(&find_trace_context(kafka_message)));

    consumer_span
}
```

The space between the HTTP and Kafka spans includes the wait for the next poll. The polling interval in this example is 500 ms. The indexing call itself took 6.6 ms. These timings are from one local request. The sequence diagrams also show methods like `insert_order` which don’t have their own span.

To find a sampled request, copy the `x-trace-id` response header and use **Lookup by Trace ID** in [Jaeger](http://127.0.0.1:16687/). The [OpenTelemetry Collector](deploy/observability/otel-collector/config.yaml) forwards the traces to Jaeger and Tempo. You can also use Tempo in Grafana Explore.

The response can carry a valid trace ID even when the trace was never exported. The local [sampling ratio](config/config.yaml) of `0.1` selects about one in ten root traces. For a local debugging session you can set `APP__OTEL__SAMPLE_RATIO=1.0` on the Orders process before starting it with tracing enabled. An incoming parent trace can also determine the sampling decision.

### Monitoring with Prometheus and Grafana

A trace helps me follow one order. If several customers tell me that opening the details page takes too long, I’d like to know whether creating and confirming orders have slowed down as well.

[Prometheus](deploy/observability/prometheus/prometheus.yml) scrapes `/metrics` every five seconds. In Grafana, open [Orders Overview](http://127.0.0.1:13000/d/orders-overview/orders-overview), select `app:8080` and your Compose project, and use the same time range for the six screenshots below. The dashboard calculates request rates over rolling 20-second windows. To generate similar traffic, follow the [one-minute k6 workload](benchmark/README.md) in a separate Compose project. It seeds 10,000 orders, so keep it separate from the three-order walkthrough.

<a href="assets/orders-article-grafana.png"><img src="assets/orders-article-grafana.png" alt="Peak RPS, server percentiles, CPU, RSS and concurrent requests." width="850"></a>

I start with the request rate and latency. If latency rises while traffic stays steady, I look for a slow dependency or a queue forming inside the service. The in-flight gauge samples requests in progress, so a short burst can fall between scrapes.

<a href="assets/orders-article-traffic.png"><img src="assets/orders-article-traffic.png" alt="GET and POST rates alongside the four stacked endpoint rates." width="850"></a>

The traffic panels separate reads from writes and break them down by route. A lookup by order ID uses PostgreSQL. Both search routes use Elasticsearch. This tells me which dependency to look at first when a single route slows down.

<a href="assets/orders-article-status.png"><img src="assets/orders-article-status.png" alt="HTTP 200 and 201 responses with the share of server errors." width="850"></a>

The status panels show how many requests succeeded and how often the service returned a server error. A `201` means the order and its outbox event committed. Search can still be catching up, even when every creation succeeds.

<a href="assets/orders-article-latency.png"><img src="assets/orders-article-latency.png" alt="Server latency percentiles and p95 broken down by route." width="850"></a>

The latency panels show the time spent serving requests. I compare p95 by route to see which operation accounts for the slower responses. The percentiles are estimates from Prometheus histogram buckets over a rolling window.

<a href="assets/orders-article-resources.png"><img src="assets/orders-article-resources.png" alt="CPU relative to quota, throttling, Tokio activity, cores and memory." width="850"></a>

Compare CPU usage with the container quota and check for throttling. The memory panels show the container working set from cAdvisor and the resident memory of the Orders process. They measure different things and can move independently.

<a href="assets/orders-article-pool.png"><img src="assets/orders-article-pool.png" alt="PostgreSQL connections checked out, available and waiting." width="850"></a>

The **PostgreSQL · main pool** panel shows checked-out connections, available connections and requests waiting for one. When the wait count rises, I compare it with the latency of the PostgreSQL routes and check for long transactions. For example, a relay waiting for Kafka can keep a connection checked out even after the HTTP request has finished.

You can find the queries behind the panels in the [dashboard definition](deploy/observability/grafana/dashboards/orders-overview.json). The [metric reference](documentation/observability.md) lists the metrics and their labels.

## Application lifecycle

The [configuration](src/config.rs) is loaded from YAML. We can override individual settings using environment variables, for example `APP__LOGGING__FORMAT=text`. Locally the HTTP request has a 10-second budget. The pool allows 2 seconds to wait for an available connection. When we start a transaction, `pg-pool` sets a [transaction-local statement timeout](crates/pg-pool/src/options.rs) of 5 seconds for each SQL statement. An ordinary autocommit read through `executor()` uses the database session’s own settings. Both paths still share the HTTP request deadline when called from a request.

We expose three service endpoints.

| Endpoint | What it tells us |
| --- | --- |
| `/live` | Whether the process is alive |
| `/ready` | Whether the application is ready, including a bounded check for writable PostgreSQL |
| `/metrics` | The current Prometheus metrics |

During a database switch an instance can be alive and temporarily unable to handle orders. Restarting all the application instances wouldn’t promote a PostgreSQL standby any faster.

I would also recommend having a look at the [shutdown implementation](src/app/shutdown.rs). On shutdown we mark the service as unready first. The configured drain delay gives the routing infrastructure time to stop sending requests. We then signal cancellation, give the HTTP server time to finish and cancel requests which outlive the graceful shutdown window. We wait for background tasks with a timeout and finally try to flush the Kafka producer.

In the local configuration the drain delay is zero. The [Helm values](deploy/helm/orders/values.yaml) set a 5-second drain delay and an 80-second termination grace period for the two Orders replicas. When choosing a termination grace period remember that the drain, waiting for HTTP, waiting for workers and flushing Kafka can take time sequentially.

There’s one failure that a database readiness check alone won’t catch. A billing worker could panic while the HTTP server keeps accepting payment requests. I keep critical workers in a Tokio `JoinSet` and wait for either a shutdown signal or the first unexpected task exit. A failed worker takes the instance out of readiness and starts the same drain sequence. Orders exits with a failure code so the runtime can replace it. The final error is logged before the non-blocking writer shuts down.

If the process dies immediately there may be no time to drain anything. The pending billing operation and the outbox record are what let another instance resume the work.

## PostgreSQL and PgBouncer

There is one application pool for both SQL reads and writes. It connects through PgBouncer to the current primary. Our standby receives WAL through asynchronous streaming replication. We don’t route the order details page to the standby, so the customer doesn’t have to wait for replica catch-up after a successful confirmation on the same primary.

The migration runner has separate connection settings. Compose provides a session-preserving route for migrations. In Kubernetes the runner can use the writer service directly. The [build script](build.rs) tells Cargo to watch the [migration directory](migrations/orders) so that adding a new SQL file triggers a rebuild of the embedded migrations.

A primary failure can leave the standby missing a recently acknowledged write. For example, Billing may already know about a payment whose operation row is missing after promotion. If we’ve lost the operation ID too, we have to reconcile the provider’s records before attempting another charge.

This is why I would discuss the acceptable data loss with the team before choosing the replication configuration for a payments system. The transaction boundaries in our Rust code and the durability of an acknowledged write after failover are two different parts of that discussion.

## Docker and Kubernetes

For local development I usually want one of two setups. When working on a handler, it’s convenient to run the dependencies in Docker Compose and run the binary from the IDE on port 8080. For trying the whole example we can build the service in Docker Compose and access it on port 18080.

The extended Compose setup adds search and observability. The single Kafka broker stores its log in the `kafka-data` volume. If you start with `make docker-up`, create an order and wait for publication, you can run `make docker-down` followed by `make docker-up-search` in the same project. The indexer can read the retained event. A replication factor of one still leaves us vulnerable to losing the broker’s storage.

There is also a [Minikube setup](documentation/k8s_minikube.md). The setup with search enabled installs CloudNativePG, creates the PostgreSQL cluster with a primary and standby, builds the local images and installs the [Helm chart](deploy/helm/orders). Catalog and Billing run as separate Deployments. The Billing stub stores its operations in SQLite on a volume so it can remember them across process restarts.

In Compose the project includes an explicit procedure to promote the standby and move PgBouncer to the new writer. In Kubernetes the operator manages the PostgreSQL cluster. I put the procedures and their effects on the demo data in a separate [PostgreSQL guide](documentation/postgres.md).

If your demo database has a different checksum for [migration `0001`](migrations/orders/0001_create_orders.sql), follow the [fresh setup instructions](#quick-start). If `0001` and `0002` match, stop all old writers before applying [migration `0003`](migrations/orders/0003_track_billing_order_version.sql). Follow the [upgrade notes](documentation/k8s_minikube.md#upgrading-from-a-schema-before-migration-0003) to verify pending payments and refunds before restoring traffic.

## Testing

Let’s start with a domain test, [`confirmation_increments_version_once`](tests/unit/orders/order.rs). I keep the [unit test messages and fixtures](tests/unit/constants.rs) separate from the values published by the service.

```rust
#[test]
fn confirmation_increments_version_once() {
    let mut order = created_order();

    order.confirm().expect(CONFIRM_ORDER_ERROR);

    assert_eq!(order.status(), OrderStatus::Confirmed);
    assert_eq!(order.version().revision(), 2);
    assert_eq!(order.total().cents(), 319_800);
}
```

This fixture uses a zero tax rate to isolate the transition. This test needs no database, mock or async runtime. It checks that confirmation advances the status and revision while preserving the amount. For a rejected transition I also want to know whether the previous revision and timestamp survived unchanged.

The [billing tests](tests/unit/orders/billing_operation.rs) include `previous_attempt_cannot_settle_a_new_payment`. It’s exactly the example with versions 3 and 5 we discussed earlier. You can reproduce the problem with two Rust values representing payment attempts. There is no need to make an HTTP server deliver responses in a particular order.

For concurrent commands I want to run against PostgreSQL. A mock returning an order twice won’t tell us much about `FOR UPDATE`. Let’s walk through one [integration test](tests/container/orders_flow.rs) from confirmation to refund. We’ll use the same order throughout the test.

First we create our pickup order and try to confirm it twice. I don’t care which future finishes first, so the assertion accepts either ordering of the results.

```rust
#[tokio::test]
async fn concurrent_commands_apply_once_and_billing_recovers_lost_replies() {
    let orders_fixture = OrdersFixture::start().await;
    let billing_client = &orders_fixture.billing;
    let order_services = orders_fixture.services();
    let create_order_command = new_create_order_command();

    let order = order_services
        .handlers
        .create_order_command_handler
        .handle(create_order_command.clone())
        .await
        .expect(CREATE_ORDER_ERROR);

    assert_eq!(order.total().cents(), 345_384);

    let (confirmation_result, competing_confirmation_result) = tokio::join!(
        order_services.handlers.confirm_order_command_handler.handle(ConfirmOrderCommand { order_id: order.id() }),
        order_services.handlers.confirm_order_command_handler.handle(ConfirmOrderCommand { order_id: order.id() })
    );

    assert!(matches!(
        (confirmation_result, competing_confirmation_result),
        (Ok(_), Err(OrdersError::Domain(OrderError::InvalidTransition))) | (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(_))
    ));
```

One confirmation succeeded and the other returned `InvalidTransition`. Let’s do the same thing with two payment requests. This time I keep the operation from the successful call so we can look it up later. I also try to cancel the order while the payment is pending.

```rust
    let (payment_result, repeated_payment_result) = tokio::join!(
        order_services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id: order.id() }),
        order_services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id: order.id() })
    );

    let payment_operation = match (payment_result, repeated_payment_result) {
        (Ok(payment_operation), Err(OrdersError::Domain(OrderError::InvalidTransition)))
        | (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(payment_operation)) => payment_operation,
        command_results => panic!("expected one payment: {command_results:?}"),
    };

    assert!(matches!(
        order_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));
```

Now we can reproduce the lost reply from the beginning of the article. Our Billing test double remembers the operation ID and then returns an error. What should the reconciler do when it has no idea whether the customer was charged?

```rust
    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(LOST_PAYMENT_REPLY_ERROR),
        BillingReconciliation::Rescheduled
    );
```

It schedules another check. Here I create a fresh set of application services using the same PostgreSQL database and the same Billing double. Once the operation is due, the new reconciler can look up the original ID. We then check that the order is `Paid` and the original operation is `Succeeded`.

```rust
    let restarted_services = orders_fixture.services();

    wait_until_due().await;

    assert_eq!(
        restarted_services.reconciler.reconcile_next_pending_billing_operation().await.expect(RECOVER_PAYMENT_ERROR),
        BillingReconciliation::Settled
    );

    assert_eq!(
        restarted_services
            .handlers
            .get_order_query_handler
            .handle(GetOrderQuery { order_id: order.id() })
            .await
            .expect(GET_PAID_ORDER_ERROR)
            .0
            .status(),
        OrderStatus::Paid
    );
    assert_eq!(
        restarted_services
            .handlers
            .get_billing_operation_query_handler
            .handle(GetBillingOperationQuery {
                order_id: order.id(),
                billing_operation_id: payment_operation.id()
            })
            .await
            .expect(GET_PAYMENT_ERROR)
            .status(),
        BillingStatus::Succeeded
    );
```

Now let’s cancel the paid order using both sets of handlers. Only one request should start a refund. Its `payment_id` should point to the payment we just recovered, and we shouldn’t be able to complete the order while the refund is pending.

```rust
    let (refund_result, repeated_refund_result) = tokio::join!(
        restarted_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() }),
        order_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() })
    );

    let refund_operation = match (refund_result, repeated_refund_result) {
        (Ok(CancelOrderResult::RefundRequested(refund_operation)), Err(OrdersError::Domain(OrderError::InvalidTransition)))
        | (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(CancelOrderResult::RefundRequested(refund_operation))) => refund_operation,
        command_results => panic!("expected one refund: {command_results:?}"),
    };

    assert_eq!(refund_operation.payment_id(), Some(payment_operation.id()));
    assert!(matches!(
        restarted_services.handlers.complete_order_command_handler.handle(CompleteOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));
```

We lose the reply to the refund as well. Notice which reconciler submits the refund and which one finishes it.

```rust
    assert_eq!(
        restarted_services.reconciler.reconcile_next_pending_billing_operation().await.expect(LOST_REFUND_REPLY_ERROR),
        BillingReconciliation::Rescheduled
    );

    wait_until_due().await;

    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(RECOVER_REFUND_ERROR),
        BillingReconciliation::Settled
    );
```

What did we end up with after all those competing requests? The order should be cancelled at revision 6 and disappear from the customer’s active orders. Billing should know about exactly two operations, one payment and one refund.

```rust
    assert!(matches!(
        restarted_services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));
    assert!(matches!(
        restarted_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));

    let (cancelled_order, _) = order_services
        .handlers
        .get_order_query_handler
        .handle(GetOrderQuery { order_id: order.id() })
        .await
        .expect(GET_CANCELLED_ORDER_ERROR);

    assert_eq!((cancelled_order.status(), cancelled_order.version().revision()), (OrderStatus::Cancelled, 6));

    let billing_operation_count = billing_client.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR).len();

    assert_eq!(billing_operation_count, 2);

    let active_orders = order_services
        .handlers
        .list_customer_orders_query_handler
        .handle(ListCustomerOrdersQuery {
            customer_id: create_order_command.customer_id,
            active_only: true,
            before: None,
            limit: Some(1),
        })
        .await
        .expect(LIST_ACTIVE_ORDERS_ERROR);

    assert!(active_orders.is_empty());

    assert_persisted_lifecycle(&orders_fixture.pool, &order).await;
}
```

Finally, `assert_persisted_lifecycle` checks PostgreSQL for one order, two billing operations and the six expected events with their revisions. I keep the [expected event names](tests/container/constants.rs) separate from the service constants so the test can catch an accidental rename.

This is an integration test with real database behavior and a simulated provider failure. Recreating the services in the test process doesn’t simulate every possible process crash.

### What if the outbox insert fails?

Let’s make the outbox insert fail after we’ve written the order and its delivery details. In [`failed_outbox_insert_rolls_back_order`](tests/container/orders_flow.rs) we make PostgreSQL reject `order.created` and use a fresh customer ID so we know exactly which orders to look for.

```rust
#[tokio::test]
async fn failed_outbox_insert_rolls_back_order() {
    let orders_fixture = OrdersFixture::start().await;
    let order_services = orders_fixture.services();
    let create_order_command = new_create_order_command();

    let connection = orders_fixture.pool.get_conn().await.expect(GET_CONNECTION_ERROR);

    connection.batch_execute(REJECT_CREATED_EVENT_SQL).await.expect(REJECT_OUTBOX_ERROR);

    let creation = order_services.handlers.create_order_command_handler.handle(create_order_command.clone()).await;

    assert!(matches!(creation, Err(OrdersError::Internal(_))));

    let orders_after_failure = order_services
        .handlers
        .list_customer_orders_query_handler
        .handle(ListCustomerOrdersQuery {
            customer_id: create_order_command.customer_id,
            active_only: false,
            before: None,
            limit: None,
        })
        .await
        .expect(READ_AFTER_ROLLBACK_ERROR);

    assert!(orders_after_failure.is_empty());

    let delivery_count: i64 = connection.query_scalar("SELECT count(*) FROM order_delivery_details", &[]).await.unwrap();

    assert_eq!(delivery_count, 0);

    connection.batch_execute(ALLOW_CREATED_EVENT_SQL).await.expect(RESTORE_OUTBOX_ERROR);

    order_services
        .handlers
        .create_order_command_handler
        .handle(create_order_command)
        .await
        .expect(CREATE_AFTER_ROLLBACK_ERROR);
}
```

An error alone would also be consistent with a bug where the order committed without its event. That’s why we read the customer’s orders through the query handler and check that the list is empty. We also count the delivery rows directly in PostgreSQL. There should be none. We then remove the failure and submit the same command successfully.

What about the successful path? In [`creation_and_payment_each_commit_their_writes_in_one_transaction`](tests/container/orders_flow.rs) we compare the PostgreSQL `xmin` values before another worker changes the rows. The order, delivery and creation event share one transaction ID. Later, the payment operation, updated order and payment request event share another.

You can run these examples against disposable PostgreSQL containers. The [transaction test guide](documentation/transactions.md#local-checks) lists the commands and the rows to check after each failure.

The [HTTP tests](tests/container/orders_flow/http.rs) go through the Axum router. For example, I submit a courier order, follow its `Location` and list the customer’s orders. Only the detail response should include the recipient and address. The [OpenAPI tests](tests/container/service_lifecycle.rs) check which errors a client can expect for each operation.

In the [Kafka publisher tests](tests/container/outbox_publisher.rs), I read two records back from a real broker and check their keys, headers and payloads. A second test creates a topic with a small message limit so we can see the publisher return a delivery error.

[The Kafka projection test](tests/container/orders_projection.rs) introduces indexing failures, exercises retries and dead-letter routing and checks that the newest search document survives.

In a [billing test](tests/container/orders_flow.rs) we remove `confirmed_at` from a pending payment’s order. The worker pauses the operation before contacting Billing.

Another test starts with two pending operations. We corrupt the first order’s stored total, verify that it’s paused and then make PostgreSQL fail the lookup for the second order. Once the database is available again, the second payment goes through to the test provider. That distinction between bad data and a failed query is easy to miss in a test that only checks for an error.

## Running the application

Let’s follow one order in Swagger UI, from the first request to the refund. Run `make docker-up-search` from the repository root for the [Docker Compose setup with search enabled](documentation/docker_compose.md). You can follow along in [Swagger UI](http://127.0.0.1:18080/swagger-ui/) on your local machine or use the [Postman collection](postman).

I use fictional contact details here. The local service doesn’t check who owns the order. A deployment handling real customers would need authorization before returning order details.

### Create an order

`POST /api/v1/orders`

I chose two laptops and one pair of headphones. Here’s the request body. Notice that I only send the product IDs and quantities for the two lines. Catalog supplies the descriptions, pictures and prices.

```json
{
  "customer_id": "20000000-0000-4000-8000-000000000001",
  "sales_channel": "web",
  "fulfillment_method": "courier",
  "recipient": {
    "first_name": "Avery",
    "last_name": "Example",
    "email": "avery@example.test",
    "phone": "+1 415 555 0142"
  },
  "delivery_address": {
    "country_code": "US",
    "state": "CA",
    "city": "San Francisco",
    "postal_code": "94105",
    "address_line_1": "42 Example Lane",
    "address_line_2": "Unit 7",
    "delivery_instructions": "Ring the bell"
  },
  "items": [
    {
      "product_id": "10000000-0000-4000-8000-000000000001",
      "quantity": 2
    },
    {
      "product_id": "10000000-0000-4000-8000-000000000003",
      "quantity": 1
    }
  ]
}
```

Orders returns `201 Created`. I’ll show just the fields we need from each response. Your IDs and timestamps will be different.

```json
{
  "id": "01a28e2c-5600-72ad-8b2a-e51da0c7ca44",
  "status": "created",
  "version": 1,
  "total": "3737.76",
  "currency": "USD"
}
```

To try both [pagination examples](#search-the-index) on a fresh database, send the same request **three times in total**. Each request creates a separate order. Use the **last order’s** `id` as `{order_id}` for the rest of the walkthrough.

### Read the order by ID

`GET /api/v1/orders/{order_id}`

This time the `200 OK` response also includes `recipient` and `delivery_address`. Let’s check how we got to $3,737.76.

```json
{
  "items_count": 2,
  "total_quantity": 3,
  "subtotal": "3647.00",
  "discount": "200.00",
  "tax": "275.76",
  "shipping": "15.00",
  "total": "3737.76"
}
```

Why two lines but three units? Both MacBooks share one line, and each gets a $100 discount. The AirPods make up the second line.

### Confirm the order

`POST /api/v1/orders/{order_id}/confirm`

The `200 OK` response shows `status` as `confirmed` and `version` as `2`. The `confirmed_at` field now tells us when we confirmed the order.

### What happens when Billing loses the response?

Let’s reproduce the failure from the introduction. **Do this after confirmation and before sending the payment request.** Replace `{order_id}` with the ID of the order you just confirmed. Send this request directly to the [local Billing stub](deploy/mocks/mock.py) on port `18091`. You can use any HTTP client for this step.

```http
PUT http://127.0.0.1:18091/scenarios/{order_id}/payment
Content-Type: application/json

{"status":"succeeded","disconnect":true}
```

This tells the stub to save the charge in SQLite and close the connection before replying to the worker. The request above only configures the scenario. To start the payment, switch back to Orders on port `18080` and send an empty body.

`POST /api/v1/orders/{order_id}/pay`

Orders returns `202 Accepted` as soon as it commits the payment request. Save this `id`. It identifies the payment operation, and we’ll see it again when we request a refund.

```json
{
  "id": "01a28e2c-7d10-7134-a115-f2b6f395904c",
  "kind": "payment",
  "status": "pending",
  "amount": "3737.76",
  "currency": "USD"
}
```

Has the customer already been charged? We can’t tell from this response. The connection that closed was between the worker and Billing. We can still ask Orders about the payment by following the URL in the `Location` header.

`GET /api/v1/orders/{order_id}/operations/{operation_id}`

While the outcome is unknown, the operation stays `pending` and the order stays `payment_pending`. A second `POST /api/v1/orders/{order_id}/pay` returns `409 Conflict`. The same is true once the payment succeeds. A definitive decline would let the customer make a new attempt.

Look for `billing outcome unknown` in the Orders logs, then `billing operation settled` with the same operation ID. The worker schedules its next check 1.5 seconds after the lost reply. By the time you open Swagger UI, you may already see `succeeded`.

In the Billing stub’s access log, the worker’s first `GET /operations/{operation_id}` returns `404`. Next, look for `PUT /operations/{operation_id}` followed by `operation saved, simulating a lost response`. The stub writes this message after committing the charge to SQLite and just before closing the connection. On the next pass, the same `GET` returns `200` with the stored result. That’s how the worker learns the payment succeeded without submitting the charge again.

`GET /api/v1/orders/{order_id}`

Read the order again. Once the operation succeeds, the order is `paid` at version `4` and `paid_at` is set.

### Search the index

`GET /api/v1/orders/search?query=MacBook&limit=1`

If you placed the three orders above, the newest one should come back first. Give the outbox relay, Kafka consumer and Elasticsearch a moment to catch up if you don’t see `paid` yet. Notice that the AirPods are there too. A match on the MacBook line brings back the whole order.

Let’s find the second order two ways. First, copy `next_cursor` from the first response into `cursor` and keep the query and limit unchanged. Then jump straight to page two using the brand and category filters.

`GET /api/v1/orders/search?query=MacBook&limit=1&cursor={next_cursor}`

`GET /api/v1/orders/search/page?brand=Apple&category=Laptops&sort_by=created_at&sort_order=desc&limit=1&page=2`

| Request | Order returned | Pagination fields |
| --- | --- | --- |
| First MacBook match | Newest order, the one we paid for | `next_cursor` |
| MacBook search with the cursor | Second newest order | `next_cursor` |
| Apple laptops, page 2 | Same second newest order | `page: 2`, `total: 3` |

Compare `orders[0].id` in the last two responses. The IDs match here because all three orders contain an Apple laptop and both searches put the newest order first. Only the numbered page tells us how many orders matched.

### Cancel and refund

`POST /api/v1/orders/{order_id}/cancel`

Go back to the order we paid for. Cancelling it moves the order to `refund_pending`. The `202 Accepted` response gives us a new operation ID. Compare `payment_id` with the `id` we saved when we paid.

```json
{
  "id": "01a28e2c-cb30-7457-8abc-d88528af1780",
  "kind": "refund",
  "status": "pending",
  "payment_id": "01a28e2c-7d10-7134-a115-f2b6f395904c",
  "amount": "3737.76",
  "currency": "USD"
}
```

`GET /api/v1/orders/{order_id}/operations/{operation_id}`

This time use the refund’s `id` as `{operation_id}`. Once its status changes to `succeeded`, read the order one last time.

`GET /api/v1/orders/{order_id}`

```json
{
  "status": "cancelled",
  "version": 6,
  "paid_at": "2026-12-19T12:00:12Z",
  "refunded_at": "2026-12-19T12:00:31Z",
  "cancelled_at": "2026-12-19T12:00:31Z"
}
```

We can still see when the customer paid. The matching `refunded_at` and `cancelled_at` timestamps show that we recorded both changes together when the refund succeeded.

## Do we need all of this for every microservice?

Would I start with Kafka and Elasticsearch if all I needed was a REST API to create an order and look it up by ID? I’d be quite happy to start with Axum and PostgreSQL. In this project you can already see which parts of the application we can run independently. With search disabled we can still place an order, pay for it and get a refund.

When I look back at the code, I find it useful to ask which requirement led me to each decision.

| What do we need to do? | What did I use? |
| --- | --- |
| Reject a payment for an unconfirmed order, wherever the command comes from | A transition rule in the `Order` aggregate |
| Let only one of two concurrent confirmations succeed | A PostgreSQL row lock held until the transaction ends |
| Save the order and its event together | A transactional outbox |
| Find out what happened to a payment after a restart | A stored billing operation and a lookup by operation ID |
| Find an order by the products the customer bought | An Elasticsearch projection of the purchased items |
| Keep a late or duplicate event from overwriting a newer search result | The order revision as the document’s external version |

If our support team only looked up orders by ID, I’d leave out the search index and its consumer. I’d keep the separate command and query handlers. Even with one table, confirming an order and showing it to the customer have very different requirements.

## Conclusion

In this example we implemented a REST API, two HTTP clients, PostgreSQL repositories, a transactional outbox with a polling publisher and a Kafka consumer for updating Elasticsearch.

For me the main advantage of this structure is that I can open one use case and see which clients it calls, which repositories it uses and where the transaction starts and finishes. For example, if you compare `CreateOrderCommandHandler::handle` and `PayOrderCommandHandler::handle`, the first one calls Catalog before opening a transaction. In the second one you won’t find a call to Billing at all. For this we have a separate worker and the same application and repository layers.

Let’s go back to the payment we discussed at the beginning of the article. By the time the worker calls Billing, we’ve already saved the payment operation and its ID in PostgreSQL. If the customer clicks Pay again while the payment is pending, the order won’t allow a second payment. Even if we restart the application, the worker can use the same operation ID to ask Billing what happened to the first one.

Of course, there are many ways to implement the same functionality. For example, I decided to run the HTTP server, the Kafka consumers and the background workers in the same application. Depending on the project, I might deploy them separately. This is my own take on how to apply Clean Architecture and CQRS to an orders service in Rust.

Rust has its own syntax, and the absence of a garbage collector influences how we structure our code. We have to decide who owns an order and which methods need to borrow it. One thing I like about Rust is that I can see those decisions right in the method signatures. `Order::confirm` takes `&mut self` to update the order. `BillingOperation::payment` borrows `&Order` to create a payment, and the handler can keep using the same order.

For me, Clean Architecture and CQRS fit Rust very well. I like how the code turned out, and I find it just as comfortable to write clean, idiomatic backend code in Rust as I do in Go, Java or Kotlin.

Here is the [GitHub repository with the complete source code](https://github.com/AleksK1NG/Rust_Clean_Architecture_CQRS).

I’d love to hear how you would implement this service. If you find this project useful or use it as a reference, I’d appreciate a link back to the [original repository and article](https://github.com/AleksK1NG/Rust_Clean_Architecture_CQRS).

A GitHub star is always welcome! ⭐

### Get in touch

If you have any questions or suggestions, feel free to send me a private message or an email.

- [LinkedIn](https://www.linkedin.com/in/alexander-bryksin/)
- [GitHub](https://github.com/AleksK1NG)
- [Telegram @AlexanderBryksin](https://t.me/AlexanderBryksin)
- [alexander.bryksin57@gmail.com](mailto:alexander.bryksin57@gmail.com)

Thank you all for reading! 👨‍💻

## Appendix: My PostgreSQL and async context libraries

### Why I wrote these libraries

I wanted to share a transaction across repository calls and carry a request deadline through async calls without adding a parameter to every method. I couldn’t find a combination of Rust libraries I was comfortable using for both, so I wrote two and included them in the [workspace](crates).

- [pg-pool](crates/pg-pool) wraps `deadpool-postgres` and `tokio-postgres`. It provides task-local transaction routing, statement timeouts, pool metrics and migrations.
- [tokio-async-context](crates/tokio-async-context) lets me set the request ID, deadline and cancellation token in middleware and access the context inside an async call without adding a context parameter to each method.

The two contexts have different lifetimes. Middleware sets up request metadata and cancellation for the whole request. A command or a single worker operation installs its own `#[transaction_context]`. It can start a transaction later, finish it before an HTTP call and open another one to save the result.

### Request context and middleware implementation

In [Cargo.toml](Cargo.toml) I enable `request-metadata` for `tokio-async-context` 0.2. Calling `AsyncContext::new()` alone creates an empty context. In the [middleware](src/infra/middleware.rs) I read the incoming request ID or generate a UUID, then use `AsyncContext::from_request_id` to create the context.

```rust
/// Propagate the request ID and trace context. Return 504 on deadline expiry and 503 on cancellation.
pub async fn async_context_middleware(State(async_context_settings): State<AsyncContextSettings>, mut http_request: Request, next_service: Next) -> Response {
    let request_id = parse_request_id(http_request.headers()).unwrap_or_else(Uuid::new_v4);

    let current_span = tracing::Span::current();
    let mut async_context = AsyncContext::from_request_id(request_id).with_timeout(async_context_settings.request_timeout);

    let span_context = current_span.context().span().span_context().clone();
    if span_context.is_valid() {
        async_context = async_context.with_trace_id(span_context.trace_id().to_string());
    }

    // Cancel child tasks when the request future is dropped.
    let _cancel_on_drop = async_context.cancellation().drop_guard();
    http_request.extensions_mut().insert(async_context.clone());

    current_span.record("request_id", tracing::field::display(request_id));

    let handle_request = next_service.run(http_request);

    let request_result = tokio::select! {
        biased;

        () = async_context_settings.requests_cancel.cancelled() => {
            async_context.cancel();

            Err(StopReason::Cancelled)
        }

        request_result = async_context.run_with_timeout(handle_request) => request_result,
    };

    let mut http_response = match request_result {
        Ok(http_response) => http_response,
        Err(StopReason::DeadlineExceeded) => ApiError::new(StatusCode::GATEWAY_TIMEOUT, DEADLINE_EXCEEDED_CODE, DEADLINE_EXCEEDED_MESSAGE).into_response(),
        Err(_) => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, REQUEST_CANCELLED_CODE, REQUEST_CANCELLED_MESSAGE).into_response(),
    };

    if let Ok(request_id_header) = HeaderValue::from_str(&request_id.to_string()) {
        http_response.headers_mut().insert(REQUEST_ID_HEADER, request_id_header);
    }

    http_response
}
```

### How transaction context works under the hood

For `pg-pool` 0.2 I enable `transaction-context` and `macros` in [Cargo.toml](Cargo.toml) to use `#[transaction_context]`.

The [attribute](crates/pg-pool-macros/src/lib.rs) wraps the body in `pg_pool::context::scope(async move { … }).await`. A nested scope reuses the outer one. A second active transaction in that scope fails with `TransactionAlreadyActive`.

[DbPool::start_transaction_with](crates/pg-pool/src/context.rs) reserves the slot before waiting for a connection, sends `BEGIN READ WRITE` and applies [local settings](crates/pg-pool/src/options.rs). The statement timeout includes time spent waiting for the row lock. Once active, the session is shared by the handlers’ sequential repository calls. An executor from another pool fails with `TransactionPoolMismatch`, even when both pools point to the same database.

[DbExecutorExt](crates/pg-pool/src/query.rs) obtains a query handle, prepares the SQL through the session cache, binds parameters and releases the handle after the call. A second simultaneous query on the same contextual session can fail with `TransactionBusy`. Run dependent statements sequentially. A task started with `tokio::spawn` does not inherit the transaction. A new `executor()` in that task can run an independent statement in autocommit.

For more examples, see the [Orders transaction guide](documentation/transactions.md) and [six ways to use pg-pool](crates/pg-pool/docs/microservice.md).

## License and attribution

**Code.** The [MIT License](LICENSE) covers the Orders source code, tests, configuration files, scripts, Postman collection and code examples, including those in this article. The crates in [`crates/`](crates/) retain their own licenses.

**Article and illustrations.** The article, documentation text and original diagrams and illustrations are © 2026 Alexander Bryksin and licensed separately under [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/). You may share, translate and adapt them for noncommercial purposes. Third-party material remains subject to its own terms.

When sharing, credit the author, retain the copyright and license notices, link to the original where reasonably practical and indicate any changes, including translations. For online publications, please use this credit line and add a note about any changes you made.

> [Clean Architecture and CQRS in Rust: Building a REST API with Axum, PostgreSQL, Kafka and Elasticsearch](https://github.com/AleksK1NG/Rust_Clean_Architecture_CQRS#readme) by [Alexander Bryksin](https://github.com/AleksK1NG) · © 2026 Alexander Bryksin · [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/)

For commercial use of the article or illustrations, please [contact me](mailto:alexander.bryksin57@gmail.com).
