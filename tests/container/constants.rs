// PostgreSQL pool.
pub(super) const READ_ONLY_OFF: &str = "off";
pub(super) const LOCAL_STATEMENT_TIMEOUT: &str = "1234ms";
pub(super) const DEFAULT_STATEMENT_TIMEOUT: &str = "0";
pub(super) const TEST_APPLICATION_NAME: &str = "orders-test";
pub(super) const INVALID_INTEGER: &str = "not an integer";
pub(super) const COPY_ROWS: &[u8] = b"4\n5\n";

// Fixtures.
pub(super) const READ_CONFIG_ERROR: &str = "read base configuration";
pub(super) const DECODE_CONFIG_ERROR: &str = "decode base configuration";
pub(super) const CONTAINER_HOST_ERROR: &str = "get container host";
pub(super) const MAPPED_PORT_ERROR: &str = "get mapped container port";

// PostgreSQL container.
pub(super) const POSTGRES_IMAGE: &str = "postgres";
pub(super) const POSTGRES_TAG: &str = "18";
pub(super) const POSTGRES_LISTENING_LOG: &str = "listening on IPv4 address";
pub(super) const POSTGRES_READY_LOG: &str = "database system is ready to accept connections";
pub(super) const POSTGRES_USER_ENV: &str = "POSTGRES_USER";
pub(super) const TEST_DB_USER: &str = "orders";
pub(super) const POSTGRES_PASSWORD_ENV: &str = "POSTGRES_PASSWORD";
pub(super) const TEST_DB_PASSWORD: &str = "orders";
pub(super) const POSTGRES_DB_ENV: &str = "POSTGRES_DB";
pub(super) const TEST_DB_NAME: &str = "orders";
pub(super) const START_POSTGRES_ERROR: &str = "start PostgreSQL with Testcontainers";
pub(super) const POSTGRES_READY: &str = "PostgreSQL readiness";
pub(super) const MIGRATE_TEST_DATABASE_ERROR: &str = "run test database migrations";
pub(super) const CONNECT_POSTGRES_ERROR: &str = "connect to PostgreSQL";

// Elasticsearch container.
pub(super) const SEARCH_IMAGE: &str = "elasticsearch";
pub(super) const SEARCH_TAG: &str = "9.5.5";
pub(super) const SEARCH_HEALTH_PATH: &str = "/_cluster/health?wait_for_status=yellow&timeout=1s";
pub(super) const DISCOVERY_TYPE_KEY: &str = "discovery.type";
pub(super) const SINGLE_NODE_DISCOVERY: &str = "single-node";
pub(super) const SEARCH_SECURITY_KEY: &str = "xpack.security.enabled";
pub(super) const DISABLE_SEARCH_SECURITY: &str = "false";
pub(super) const JAVA_OPTIONS_ENV: &str = "ES_JAVA_OPTS";
pub(super) const SEARCH_HEAP_OPTIONS: &str = "-Xms512m -Xmx512m";
pub(super) const START_SEARCH_ERROR: &str = "start Elasticsearch with Testcontainers";
pub(super) const CREATE_SEARCH_REPOSITORY_ERROR: &str = "create search repository";
pub(super) const CREATE_INDEX_ERROR: &str = "create orders index";

// Kafka container.
pub(super) const KAFKA_TAG: &str = "4.3.1";
pub(super) const REBALANCE_DELAY_ENV: &str = "KAFKA_GROUP_INITIAL_REBALANCE_DELAY_MS";
pub(super) const NO_REBALANCE_DELAY: &str = "0";
pub(super) const START_KAFKA_ERROR: &str = "start Kafka with Testcontainers";
pub(super) const CREATE_TOPICS_ERROR: &str = "create test topics";

// Order lifecycle.
pub(super) const PRODUCT_SKU: &str = "MBP";
pub(super) const PRODUCT_NAME: &str = "MacBook Pro";
pub(super) const USD_CURRENCY: &str = "USD";
pub(super) const LOCK_BILLING_OPERATIONS_ERROR: &str = "failed to lock billing operations";
pub(super) const DUPLICATE_BILLING_ERROR: &str = "must not charge or refund twice";
pub(super) const BILLING_SERVICE: &str = "billing";
pub(super) const LOST_PROVIDER_RESPONSE: &str = "response lost after committing provider operation";
pub(super) const PRODUCT_ID_FIELD: &str = "product_id";
pub(super) const SKU_FIELD: &str = "sku";
pub(super) const NAME_FIELD: &str = "name";
pub(super) const PRICE_FIELD: &str = "unit_price";
pub(super) const QUANTITY_FIELD: &str = "quantity";
pub(super) const STORE_UNKNOWN_ORDER_ERROR: &str = "store unknown order status";
pub(super) const UNKNOWN_BILLING_STATUS: &str = "future_billing_status";
pub(super) const STORE_UNKNOWN_BILLING_ERROR: &str = "store unknown billing status";
pub(super) const RUN_MIGRATIONS_ERROR: &str = "run order migrations";
pub(super) const BUILD_ORDER_SERVICES_ERROR: &str = "build order services";
pub(super) const FIRST_ORDER_ERROR: &str = "first order";
pub(super) const SECOND_ORDER_ERROR: &str = "second order";
pub(super) const CREATE_ORDER_ERROR: &str = "create order";
pub(super) const LOST_PAYMENT_REPLY_ERROR: &str = "lost payment reply";
pub(super) const RECOVER_PAYMENT_ERROR: &str = "recover payment";
pub(super) const GET_PAID_ORDER_ERROR: &str = "paid order";
pub(super) const GET_PAYMENT_ERROR: &str = "payment";
pub(super) const LOST_REFUND_REPLY_ERROR: &str = "lost refund reply";
pub(super) const RECOVER_REFUND_ERROR: &str = "recover refund";
pub(super) const GET_CANCELLED_ORDER_ERROR: &str = "cancelled order";
pub(super) const LIST_ACTIVE_ORDERS_ERROR: &str = "list active orders";
pub(super) const COUNT_ORDERS_ERROR: &str = "count created orders";
pub(super) const READ_OUTBOX_ERROR: &str = "read outbox";

// Expected revisions and event names.
pub(super) const CREATED_VERSION: &str = "1";
pub(super) const CREATED_EVENT: &str = "order.created";
pub(super) const CONFIRMED_VERSION: &str = "2";
pub(super) const CONFIRMED_EVENT: &str = "order.confirmed";
pub(super) const PAYMENT_REQUESTED_VERSION: &str = "3";
pub(super) const PAYMENT_REQUESTED_EVENT: &str = "order.payment_requested";
pub(super) const PAID_VERSION: &str = "4";
pub(super) const PAID_EVENT: &str = "order.paid";
pub(super) const REFUND_REQUESTED_VERSION: &str = "5";
pub(super) const REFUND_REQUESTED_EVENT: &str = "order.refund_requested";
pub(super) const CANCELLED_VERSION: &str = "6";
pub(super) const CANCELLED_EVENT: &str = "order.cancelled";
pub(super) const COUNT_BILLING_ERROR: &str = "count billing operations";

// HTTP commands.
pub(super) const CREATE_HTTP_ORDER_ERROR: &str = "create order for HTTP";
pub(super) const CONFIRM_ACTION: &str = "confirm";
pub(super) const EMPTY_JSON_OBJECT: &str = "{}";
pub(super) const UNSUPPORTED_ACTION: &str = "unsupported";
pub(super) const PAY_ACTION: &str = "pay";
pub(super) const SUBMIT_HTTP_PAYMENT_ERROR: &str = "submit HTTP payment";
pub(super) const SETTLE_HTTP_PAYMENT_ERROR: &str = "settle HTTP payment";
pub(super) const COMPLETE_ACTION: &str = "complete";
pub(super) const HTTP_PAYMENT_ERROR: &str = "HTTP payment";
pub(super) const CREATE_HTTP_CANCELLATION_ERROR: &str = "create order to cancel via HTTP";
pub(super) const CANCEL_ACTION: &str = "cancel";
pub(super) const CREATE_CANCELLATION_ORDER_ERROR: &str = "create order for cancellation";
pub(super) const CREATE_COMPLETION_ORDER_ERROR: &str = "create order for completion";
pub(super) const CONFIRM_ORDER_ERROR: &str = "confirm";
pub(super) const PAY_ORDER_ERROR: &str = "pay";
pub(super) const SUBMIT_PAYMENT_ERROR: &str = "submit payment";
pub(super) const SETTLE_PAYMENT_ERROR: &str = "settle payment";
pub(super) const READ_AFTER_RACE_ERROR: &str = "read order after race";
pub(super) const REJECT_OUTBOX_ERROR: &str = "reject new outbox events";
pub(super) const READ_AFTER_ROLLBACK_ERROR: &str = "read after failed outbox insert";
pub(super) const RESTORE_OUTBOX_ERROR: &str = "restore outbox";
pub(super) const CREATE_AFTER_ROLLBACK_ERROR: &str = "new creation succeeds after rollback";
pub(super) const BUILD_REQUEST_ERROR: &str = "build HTTP request";
pub(super) const SEND_REQUEST_ERROR: &str = "send HTTP request";
pub(super) const MISSING_BILLING_LOCATION: &str = "billing Location";
pub(super) const INVALID_BILLING_LOCATION: &str = "valid Location";
pub(super) const READ_BODY_ERROR: &str = "read response body";
pub(super) const DECODE_RESPONSE_ERROR: &str = "decode response JSON";

// Billing reconciliation.
pub(super) const CLAIM_ERROR: &str = "claim";
pub(super) const MISSING_PENDING_PAYMENT: &str = "pending payment";
pub(super) const RECLAIM_ERROR: &str = "reclaim";
pub(super) const MISSING_EXPIRED_PAYMENT: &str = "expired payment";
pub(super) const STALE_UPDATE_ERROR: &str = "stale update";
pub(super) const CURRENT_UPDATE_ERROR: &str = "current update";
pub(super) const GET_CONNECTION_ERROR: &str = "failed to get a database connection";
pub(super) const CONFIRM_FIRST_ORDER_ERROR: &str = "confirm first";
pub(super) const FIRST_PAYMENT_ERROR: &str = "first payment";
pub(super) const CONFIRM_SECOND_ORDER_ERROR: &str = "confirm second";
pub(super) const SECOND_PAYMENT_ERROR: &str = "second payment";
pub(super) const CORRUPT_TOTAL_ERROR: &str = "invalidate first total";
pub(super) const CHECK_PAUSED_ERROR: &str = "check paused operation";
pub(super) const SIMULATE_DATABASE_FAILURE_ERROR: &str = "simulate database failure";
pub(super) const RESTORE_ORDERS_ERROR: &str = "restore orders";
pub(super) const PROCESS_SECOND_PAYMENT_ERROR: &str = "process second payment";
pub(super) const ID_FIELD: &str = "id";

// Catalog fixture.
pub(super) const LAPTOP_NAME: &str = "Laptop";
pub(super) const CURRENCY_FIELD: &str = "currency";
pub(super) const AVAILABLE_FIELD: &str = "available";
pub(super) const CATALOG_PATH: &str = "/products/lookup";
pub(super) const EPHEMERAL_ADDRESS: &str = "127.0.0.1:0";
pub(super) const CATALOG_LISTENER_ERROR: &str = "catalog listener";
pub(super) const HTTP_CLIENT_ERROR: &str = "HTTP client";
pub(super) const CATALOG_CLIENT_ERROR: &str = "catalog client";
pub(super) const CATALOG_SERVICE: &str = "catalog";
pub(super) const EXPECTED_DUPLICATE_PRODUCT: &str = "expected duplicate catalog product";
pub(super) const DUPLICATE_PRODUCT_MESSAGE: &str = "duplicate product";
pub(super) const ROW_COUNTS_ERROR: &str = "row counts";
pub(super) const REQUEST_PAYMENT_ERROR: &str = "request payment";
pub(super) const SIMULATE_MISMATCH_ERROR: &str = "simulate mismatch";
pub(super) const PAUSED_ERROR: &str = "paused";
pub(super) const CATALOG_ADDRESS_ERROR: &str = "catalog address";
pub(super) const CATALOG_URL_ERROR: &str = "catalog URL";

// Orders projection.
pub(super) const INDEXING_FAILURE: &str = "injected indexing failure";
pub(super) const PRODUCER_ERROR: &str = "producer";
pub(super) const CONSUMERS_ERROR: &str = "orders consumers";
pub(super) const DLQ_GROUP: &str = "assert-orders-dlq";
pub(super) const DLQ_CONSUMER_ERROR: &str = "DLQ consumer";
pub(super) const CONFIRMED_SEARCH_CONDITION: &str = "search sees a confirmed order after retry";
pub(super) const DUPLICATE_SNAPSHOT_CONDITION: &str = "duplicate old snapshot is harmless";
pub(super) const SEARCH_ERROR: &str = "search";
pub(super) const INVALID_EVENT_KEY: &str = "bad-event";
pub(super) const MALFORMED_JSON: &[u8] = b"broken json";
pub(super) const RECEIVE_MALFORMED_ERROR: &str = "receive malformed event";
pub(super) const DLQ_ERROR: &str = "DLQ";
pub(super) const SETTLE_ERROR: &str = "settle";
pub(super) const COMPLETE_ORDER_ERROR: &str = "complete";
pub(super) const COMPLETED_EVENT: &str = "order.completed";
pub(super) const RECEIVE_EXHAUSTED_ERROR: &str = "receive exhausted event";
pub(super) const EXPECTED_RETRY_COUNT: &str = "2";
pub(super) const JOIN_CONSUMER_ERROR: &str = "join consumer";
pub(super) const CONSUMER_STOPPED_ERROR: &str = "consumer stopped";
pub(super) const CUSTOMER_ID_FIELD: &str = "customer_id";
pub(super) const STATUS_FIELD: &str = "status";
pub(super) const CREATED_STATUS: &str = "created";
pub(super) const VERSION_FIELD: &str = "version";
pub(super) const TOTAL_FIELD: &str = "total";
pub(super) const ITEMS_FIELD: &str = "items";
pub(super) const INDEXED_PRODUCT_NAME: &str = "Apple MacBook Pro";
pub(super) const CREATED_AT_FIELD: &str = "created_at";
pub(super) const UPDATED_AT_FIELD: &str = "updated_at";
pub(super) const RESTORE_ORDER_ERROR: &str = "restore order snapshot";
pub(super) const SERIALIZE_ORDER_ERROR: &str = "serialize order";
pub(super) const ORDER_AGGREGATE_TYPE: &str = "order";
pub(super) const PUBLISH_EVENT_ERROR: &str = "publish test event";

// PostgreSQL outbox.
pub(super) const TEXT_FIELD: &str = "text";
pub(super) const EVENT_TEXT: &str = "текст";
pub(super) const SKIP_LOCKED_ERROR: &str = "the second worker skips the locked row";

// Outbox relay.
pub(super) const BROKER_FAILURE: &str = "simulated broker outage";
pub(super) const PROCESSED_AFTER_RETRY_ERROR: &str = "the retry marks the outbox event as processed";
pub(super) const DELETE_EXPIRED_ERROR: &str = "delete expired outbox row";
pub(super) const COMMENT_AGGREGATE_TYPE: &str = "comment";
pub(super) const COMMENT_CREATED_EVENT: &str = "comment.created";

// Service lifecycle.
pub(super) const SERIALIZE_OPENAPI_ERROR: &str = "serialize OpenAPI specification";
pub(super) const ORDERS_PATH: &str = "/api/v1/orders";
pub(super) const LIST_ORDERS_OPERATION: &str = "list_customer_orders";
pub(super) const ORDER_PATH: &str = "/api/v1/orders/{order_id}";
pub(super) const GET_ORDER_OPERATION: &str = "get_order";
pub(super) const BILLING_OPERATION_PATH: &str = "/api/v1/orders/{order_id}/operations/{operation_id}";
pub(super) const GET_BILLING_OPERATION: &str = "get_billing_operation";
pub(super) const SEARCH_PATH: &str = "/api/v1/orders/search";
pub(super) const SEARCH_OPERATION: &str = "search_orders";
pub(super) const PATHS_FIELD: &str = "paths";
pub(super) const GET_METHOD: &str = "get";
pub(super) const OPERATION_ID_FIELD: &str = "operationId";
pub(super) const MISSING_PATHS: &str = "missing OpenAPI paths";
pub(super) const INVALID_PATH: &str = "invalid OpenAPI path";
pub(super) const SUMMARY_FIELD: &str = "summary";
pub(super) const DESCRIPTION_FIELD: &str = "description";
pub(super) const PARAMETERS_FIELD: &str = "parameters";
pub(super) const POST_METHOD: &str = "post";
pub(super) const IDEMPOTENCY_HEADER: &str = "Idempotency-Key";
pub(super) const RESPONSES_FIELD: &str = "responses";
pub(super) const MISSING_RESPONSES: &str = "missing operation responses";
pub(super) const COMPONENTS_FIELD: &str = "components";
pub(super) const SCHEMAS_FIELD: &str = "schemas";
pub(super) const MISSING_SCHEMAS: &str = "missing OpenAPI schemas";
pub(super) const CREATE_ORDER_SCHEMA: &str = "CreateOrderRequest";
pub(super) const PROPERTIES_FIELD: &str = "properties";
pub(super) const MISSING_ORDER_INPUT: &str = "missing order input";
pub(super) const ORDER_ID_FIELD: &str = "order_id";
pub(super) const SERVER_GENERATES_ID_ERROR: &str = "the service assigns order IDs";
pub(super) const INFO_FIELD: &str = "info";
pub(super) const CONTACT_FIELD: &str = "contact";
pub(super) const CONTACT_NAME: &str = "Alexander Bryksin";
pub(super) const EMAIL_FIELD: &str = "email";
pub(super) const CONTACT_EMAIL: &str = "alexander.bryksin57@gmail.com";
pub(super) const URL_FIELD: &str = "url";
pub(super) const CONTACT_URL: &str = "https://github.com/AleksK1NG";
pub(super) const MISSING_DESCRIPTION: &str = "missing API description";
pub(super) const LINKEDIN_URL: &str = "https://www.linkedin.com/in/alexander-bryksin/";
pub(super) const MISSING_LINKEDIN: &str = "missing author LinkedIn link";
pub(super) const ALL_OF_FIELD: &str = "allOf";

// Service process and probes.
pub(super) const LOOPBACK_HOST: &str = "127.0.0.1";
pub(super) const BIND_HTTP_ERROR: &str = "bind an available HTTP port";
pub(super) const LOCAL_ADDRESS_ERROR: &str = "get local HTTP address";
pub(super) const START_SERVICE_ERROR: &str = "start orders_service";
pub(super) const WAIT_READY_ERROR: &str = "wait for service readiness";
pub(super) const LIVE_PATH: &str = "/live";
pub(super) const METRICS_PATH: &str = "/metrics";
pub(super) const OPENAPI_PATH: &str = "/api-docs/openapi.json";
pub(super) const DISABLED_SEARCH_ERROR: &str = "disabled search is in the contract";
pub(super) const READ_OPENAPI_ERROR: &str = "read OpenAPI specification";
pub(super) const READ_PATHS_ERROR: &str = "read OpenAPI paths";
pub(super) const OK_STATUS: &str = "200";
pub(super) const ACCEPTED_STATUS: &str = "202";
pub(super) const MISSING_ROUTE: &str = "route missing from OpenAPI specification";
pub(super) const GENERIC_COMMAND_PATH: &str = "/api/v1/orders/{order_id}/{command}";
pub(super) const GENERIC_ROUTE_ERROR: &str = "generic route still present in OpenAPI specification";
pub(super) const BUILD_INFO_PREFIX: &str = "orders_build_info{";
pub(super) const MISSING_BUILD_INFO: &str = "orders_build_info metric missing";
pub(super) const POOL_METRIC_PREFIX: &str = "orders_db_pool_max_connections{";
pub(super) const MISSING_POOL_METRIC: &str = "PostgreSQL pool metric missing";
pub(super) const PAUSE_POSTGRES_ERROR: &str = "pause PostgreSQL";
pub(super) const WAIT_NOT_READY_ERROR: &str = "wait for readiness to fail while PostgreSQL is unavailable";
pub(super) const RESUME_POSTGRES_ERROR: &str = "resume PostgreSQL";
pub(super) const WAIT_RECOVERY_ERROR: &str = "wait for readiness to recover after PostgreSQL resumes";
pub(super) const PROCESS_ID_ERROR: &str = "get orders_service process ID";
pub(super) const KILL_COMMAND: &str = "kill";
pub(super) const TERMINATE_SIGNAL: &str = "-TERM";
pub(super) const SEND_SIGNAL_ERROR: &str = "send SIGTERM";
pub(super) const WAIT_SHUTDOWN_READINESS_ERROR: &str = "wait for readiness to fail on SIGTERM";
pub(super) const SHUTDOWN_TIMEOUT_ERROR: &str = "orders_service did not stop in time";
pub(super) const WAIT_EXIT_ERROR: &str = "wait for orders_service to exit";

// Subprocess configuration.
pub(super) const CONFIG_ARGUMENT: &str = "--config";
pub(super) const APP_ENV_PREFIX: &str = "APP__";
pub(super) const CONNECTION_SECTION: &str = "CONNECTION";
pub(super) const MIGRATIONS_SECTION: &str = "MIGRATIONS";
pub(super) const HTTP_ADDRESS_ENV: &str = "APP__HTTP__ADDR";
pub(super) const OTEL_ENABLED_ENV: &str = "APP__OTEL__ENABLED";
pub(super) const ENV_FALSE: &str = "false";
pub(super) const DRAIN_DELAY_ENV: &str = "APP__SERVICE__SHUTDOWN_DRAIN_DELAY_MS";
pub(super) const DRAIN_DELAY_MS: &str = "2000";
pub(super) const SHUTDOWN_TIMEOUT_ENV: &str = "APP__SERVICE__GRACEFUL_SHUTDOWN_TIMEOUT_MS";
pub(super) const SHUTDOWN_TIMEOUT_MS: &str = "5000";
pub(super) const KAFKA_BROKERS_ENV: &str = "APP__KAFKA__BROKERS";
pub(super) const KAFKA_TOPIC_ENV: &str = "APP__KAFKA__TOPIC";
pub(super) const KAFKA_RETRY_TOPIC_ENV: &str = "APP__KAFKA__RETRY_TOPIC";
pub(super) const KAFKA_DLQ_TOPIC_ENV: &str = "APP__KAFKA__DLQ_TOPIC";
pub(super) const KAFKA_GROUP_ENV: &str = "APP__KAFKA__CONSUMER_GROUP_ID";
pub(super) const KAFKA_RETRY_GROUP_ENV: &str = "APP__KAFKA__RETRY_CONSUMER_GROUP_ID";
pub(super) const KAFKA_PARTITIONS_ENV: &str = "APP__KAFKA__TOPIC_PARTITIONS";
pub(super) const CHECK_PROCESS_ERROR: &str = "check process status";
pub(super) const READY_PATH: &str = "/ready";

// HTTP client arguments.
pub(super) const CURL_COMMAND: &str = "curl";
pub(super) const CURL_DISABLE: &str = "--disable";
pub(super) const CURL_NO_PROXY: &str = "--noproxy";
pub(super) const ALL_HOSTS: &str = "*";
pub(super) const CURL_SILENT: &str = "--silent";
pub(super) const CURL_SHOW_ERROR: &str = "--show-error";
pub(super) const CURL_MAX_TIME: &str = "--max-time";
pub(super) const CURL_TIMEOUT_SECONDS: &str = "2";
pub(super) const CURL_WRITE_OUT: &str = "--write-out";

// Kafka and search configuration.
pub(super) const BOOTSTRAP_SERVERS_KEY: &str = "bootstrap.servers";
pub(super) const MAX_MESSAGE_BYTES_KEY: &str = "max.message.bytes";
pub(super) const DLQ_MESSAGE_LIMIT: &str = "1024";
pub(super) const SEARCH_ENABLED_ENV: &str = "APP__ELASTICSEARCH__ENABLED";
pub(super) const ENV_TRUE: &str = "true";
pub(super) const SEARCH_URLS_ENV: &str = "APP__ELASTICSEARCH__URLS";
pub(super) const INVALID_SEARCH_URL: &str = "invalid";
pub(super) const CURL_STATUS_FORMAT: &str = "\n%{http_code}";
