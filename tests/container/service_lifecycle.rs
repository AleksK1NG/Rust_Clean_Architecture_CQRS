use super::constants::{
    ACCEPTED_STATUS, ALL_HOSTS, ALL_OF_FIELD, APP_ENV_PREFIX, BILLING_OPERATION_PATH, BIND_HTTP_ERROR, BOOTSTRAP_SERVERS_KEY, BUILD_INFO_PREFIX, CANCEL_ACTION,
    CHECK_PROCESS_ERROR, COMPLETE_ACTION, COMPONENTS_FIELD, CONFIG_ARGUMENT, CONFIRM_ACTION, CONNECTION_SECTION, CONTACT_EMAIL, CONTACT_FIELD, CONTACT_NAME,
    CONTACT_URL, CREATE_ORDER_SCHEMA, CURL_COMMAND, CURL_DISABLE, CURL_MAX_TIME, CURL_NO_PROXY, CURL_SHOW_ERROR, CURL_SILENT, CURL_STATUS_FORMAT,
    CURL_TIMEOUT_SECONDS, CURL_WRITE_OUT, DESCRIPTION_FIELD, DISABLED_SEARCH_ERROR, DLQ_MESSAGE_LIMIT, DRAIN_DELAY_ENV, DRAIN_DELAY_MS, EMAIL_FIELD, ENV_FALSE,
    ENV_TRUE, GENERIC_COMMAND_PATH, GENERIC_ROUTE_ERROR, GET_BILLING_OPERATION, GET_METHOD, GET_ORDER_OPERATION, HTTP_ADDRESS_ENV, ID_FIELD,
    IDEMPOTENCY_HEADER, INFO_FIELD, INVALID_PATH, INVALID_SEARCH_URL, KAFKA_BROKERS_ENV, KAFKA_DLQ_TOPIC_ENV, KAFKA_GROUP_ENV, KAFKA_PARTITIONS_ENV,
    KAFKA_RETRY_GROUP_ENV, KAFKA_RETRY_TOPIC_ENV, KAFKA_TOPIC_ENV, KILL_COMMAND, LINKEDIN_URL, LIST_ORDERS_OPERATION, LIVE_PATH, LOCAL_ADDRESS_ERROR,
    LOOPBACK_HOST, MAX_MESSAGE_BYTES_KEY, METRICS_PATH, MIGRATIONS_SECTION, MISSING_BUILD_INFO, MISSING_DESCRIPTION, MISSING_LINKEDIN, MISSING_ORDER_INPUT,
    MISSING_PATHS, MISSING_POOL_METRIC, MISSING_RESPONSES, MISSING_ROUTE, MISSING_SCHEMAS, NAME_FIELD, OK_STATUS, OPENAPI_PATH, OPERATION_ID_FIELD,
    ORDER_ID_FIELD, ORDER_PATH, ORDERS_PATH, OTEL_ENABLED_ENV, PARAMETERS_FIELD, PATHS_FIELD, PAUSE_POSTGRES_ERROR, PAY_ACTION, POOL_METRIC_PREFIX,
    POST_METHOD, PROCESS_ID_ERROR, PROPERTIES_FIELD, READ_OPENAPI_ERROR, READ_PATHS_ERROR, READY_PATH, RESPONSES_FIELD, RESUME_POSTGRES_ERROR, SCHEMAS_FIELD,
    SEARCH_ENABLED_ENV, SEARCH_OPERATION, SEARCH_PATH, SEARCH_URLS_ENV, SEND_SIGNAL_ERROR, SERIALIZE_OPENAPI_ERROR, SERVER_GENERATES_ID_ERROR,
    SHUTDOWN_TIMEOUT_ENV, SHUTDOWN_TIMEOUT_ERROR, SHUTDOWN_TIMEOUT_MS, START_SERVICE_ERROR, SUMMARY_FIELD, TERMINATE_SIGNAL, URL_FIELD, WAIT_EXIT_ERROR,
    WAIT_NOT_READY_ERROR, WAIT_READY_ERROR, WAIT_RECOVERY_ERROR, WAIT_SHUTDOWN_READINESS_ERROR,
};
use std::net::{SocketAddr, TcpListener};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use axum::http::StatusCode;
use orders_service::orders::api::http::OrdersApiDoc;
use tokio::process::{Child, Command};
use utoipa::OpenApi;

use super::fixtures::{KafkaFixture, PostgresFixture};

#[test]
fn openapi_preserves_order_read_operation_ids() -> Result<()> {
    let api_spec = serde_json::to_value(OrdersApiDoc::openapi()).context(SERIALIZE_OPENAPI_ERROR)?;

    for (path, operation_id) in [
        (ORDERS_PATH, LIST_ORDERS_OPERATION),
        (ORDER_PATH, GET_ORDER_OPERATION),
        (BILLING_OPERATION_PATH, GET_BILLING_OPERATION),
        (SEARCH_PATH, SEARCH_OPERATION),
        ("/api/v1/orders/search/page", "search_orders_page"),
    ] {
        assert_eq!(
            api_spec[PATHS_FIELD][path][GET_METHOD][OPERATION_ID_FIELD].as_str(),
            Some(operation_id),
            "{path}"
        );
    }

    Ok(())
}

#[test]
fn openapi_describes_the_error_envelope_on_each_operation() -> Result<()> {
    let api_spec = serde_json::to_value(OrdersApiDoc::openapi())?;
    let paths = api_spec[PATHS_FIELD].as_object().context(MISSING_PATHS)?;

    for (path, operations) in paths {
        for (method, operation) in operations.as_object().context(INVALID_PATH)? {
            let responses = &operation[RESPONSES_FIELD];
            let specific_errors: &[&str] = match (method.as_str(), path.as_str()) {
                (POST_METHOD, ORDERS_PATH) => &["422"],
                (POST_METHOD, _) => &["404", "409"],
                (GET_METHOD, ORDER_PATH | BILLING_OPERATION_PATH) => &["404"],
                _ => &[],
            };

            for status in ["400", "500", "503", "504"].into_iter().chain(specific_errors.iter().copied()) {
                let schema = &responses[status]["content"]["application/json"]["schema"]["$ref"];

                assert_eq!(schema, "#/components/schemas/ErrorResponse", "{method} {path} {status}");
            }
        }
    }

    Ok(())
}

#[test]
fn openapi_documents_orders_api_for_callers() -> Result<()> {
    let api_spec = serde_json::to_value(OrdersApiDoc::openapi())?;
    let api_paths = api_spec[PATHS_FIELD].as_object().context(MISSING_PATHS)?;
    let mut operation_count = 0;

    for (path, path_operations) in api_paths {
        for (http_method, api_operation) in path_operations.as_object().context(INVALID_PATH)? {
            operation_count += 1;
            let operation_name = format!("{http_method} {path}");
            ensure!(has_documentation(&api_operation[SUMMARY_FIELD]), "missing summary for {operation_name}");
            ensure!(has_documentation(&api_operation[DESCRIPTION_FIELD]), "missing description for {operation_name}");

            let operation_parameters = api_operation[PARAMETERS_FIELD].as_array();
            if path != ORDERS_PATH || http_method != POST_METHOD {
                ensure!(operation_parameters.is_some(), "missing parameters for {operation_name}");
            }

            for operation_parameter in operation_parameters.into_iter().flatten() {
                ensure!(operation_parameter[NAME_FIELD] != IDEMPOTENCY_HEADER, "unexpected header for {operation_name}");

                ensure!(
                    has_documentation(&operation_parameter[DESCRIPTION_FIELD]),
                    "missing parameter description for {operation_name}: {}",
                    operation_parameter[NAME_FIELD]
                );
            }

            for (status_code, api_response) in api_operation[RESPONSES_FIELD].as_object().context(MISSING_RESPONSES)? {
                ensure!(
                    has_documentation(&api_response[DESCRIPTION_FIELD]),
                    "missing response description for {operation_name}: {status_code}"
                );
            }
        }
    }

    assert_eq!(operation_count, 10);

    let api_schemas = api_spec[COMPONENTS_FIELD][SCHEMAS_FIELD].as_object().context(MISSING_SCHEMAS)?;

    let create_order_fields = api_schemas[CREATE_ORDER_SCHEMA][PROPERTIES_FIELD].as_object().context(MISSING_ORDER_INPUT)?;
    ensure!(
        !create_order_fields.contains_key(ORDER_ID_FIELD) && !create_order_fields.contains_key(ID_FIELD),
        SERVER_GENERATES_ID_ERROR
    );

    for (schema_name, schema) in api_schemas {
        ensure!(has_documentation(&schema[DESCRIPTION_FIELD]), "missing description for schema {schema_name}");

        if let Some(properties) = schema[PROPERTIES_FIELD].as_object() {
            for (property, schema) in properties {
                ensure!(has_property_description(schema), "missing description for {schema_name}.{property}");
            }
        }
    }

    let api_info = &api_spec[INFO_FIELD];
    assert_eq!(api_info[CONTACT_FIELD][NAME_FIELD], CONTACT_NAME);
    assert_eq!(api_info[CONTACT_FIELD][EMAIL_FIELD], CONTACT_EMAIL);
    assert_eq!(api_info[CONTACT_FIELD][URL_FIELD], CONTACT_URL);
    let api_description = api_info[DESCRIPTION_FIELD].as_str().context(MISSING_DESCRIPTION)?;
    ensure!(api_description.contains(LINKEDIN_URL), MISSING_LINKEDIN);

    Ok(())
}

fn has_documentation(documentation_value: &serde_json::Value) -> bool {
    documentation_value.as_str().is_some_and(|documentation_text| !documentation_text.trim().is_empty())
}

fn has_property_description(schema: &serde_json::Value) -> bool {
    has_documentation(&schema[DESCRIPTION_FIELD])
        || schema[ALL_OF_FIELD]
            .as_array()
            .is_some_and(|array_items| array_items.iter().any(|array_item| has_documentation(&array_item[DESCRIPTION_FIELD])))
}

#[tokio::test]
async fn service_starts_and_shuts_down_without_a_search_index() -> Result<()> {
    let (postgres_fixture, kafka_fixture) = tokio::join!(PostgresFixture::start(), KafkaFixture::start());

    let http_listener = TcpListener::bind((LOOPBACK_HOST, 0)).context(BIND_HTTP_ERROR)?;
    let service_address = http_listener.local_addr().context(LOCAL_ADDRESS_ERROR)?;

    let mut service_command_builder = service_command(service_address, &postgres_fixture, &kafka_fixture);
    drop(http_listener);
    let mut service_process = service_command_builder.spawn().context(START_SERVICE_ERROR)?;

    wait_for_ready_status(&mut service_process, service_address, StatusCode::OK).await.context(WAIT_READY_ERROR)?;

    let (liveness_response, metrics_response) = tokio::try_join!(get_http(service_address, LIVE_PATH), get_http(service_address, METRICS_PATH))?;

    ensure!(liveness_response.status == StatusCode::OK, "/live: {}", liveness_response.status);
    ensure!(metrics_response.status == StatusCode::OK, "/metrics: {}", metrics_response.status);

    let search_response = get_http(service_address, SEARCH_PATH).await?;
    let openapi_response = get_http(service_address, OPENAPI_PATH).await?;

    ensure!(
        search_response.status == StatusCode::NOT_FOUND,
        "disabled search status: {}",
        search_response.status
    );
    ensure!(
        openapi_response.status == StatusCode::OK && !openapi_response.body.contains(SEARCH_PATH),
        DISABLED_SEARCH_ERROR
    );
    let api_spec: serde_json::Value = serde_json::from_str(&openapi_response.body).context(READ_OPENAPI_ERROR)?;
    let api_paths = api_spec[PATHS_FIELD].as_object().context(READ_PATHS_ERROR)?;
    let operation_count: usize = api_paths.values().filter_map(serde_json::Value::as_object).map(serde_json::Map::len).sum();

    assert_eq!(operation_count, 8);

    for (order_action, expected_statuses) in [
        (CONFIRM_ACTION, &[OK_STATUS][..]),
        (PAY_ACTION, &[ACCEPTED_STATUS][..]),
        (CANCEL_ACTION, &[OK_STATUS, ACCEPTED_STATUS][..]),
        (COMPLETE_ACTION, &[OK_STATUS][..]),
    ] {
        let path = format!("/api/v1/orders/{{order_id}}/{order_action}");
        let operation_responses = api_paths.get(&path).context(MISSING_ROUTE)?[POST_METHOD][RESPONSES_FIELD]
            .as_object()
            .with_context(|| format!("read OpenAPI responses for {path}"))?;

        for status_code in expected_statuses {
            ensure!(
                operation_responses.contains_key(*status_code),
                "OpenAPI does not describe status {status_code} for {path}"
            );
        }
    }

    ensure!(!api_paths.contains_key(GENERIC_COMMAND_PATH), GENERIC_ROUTE_ERROR);

    ensure!(
        metrics_response.body.lines().any(|line| line.starts_with(BUILD_INFO_PREFIX)),
        MISSING_BUILD_INFO
    );
    ensure!(
        metrics_response.body.lines().any(|line| line.starts_with(POOL_METRIC_PREFIX)),
        MISSING_POOL_METRIC
    );

    postgres_fixture.container.pause().await.context(PAUSE_POSTGRES_ERROR)?;
    wait_for_ready_status(&mut service_process, service_address, StatusCode::SERVICE_UNAVAILABLE)
        .await
        .context(WAIT_NOT_READY_ERROR)?;

    let liveness_response = get_http(service_address, LIVE_PATH).await?;
    ensure!(
        liveness_response.status == StatusCode::OK,
        "/live returned {} while PostgreSQL was unavailable",
        liveness_response.status
    );

    postgres_fixture.container.unpause().await.context(RESUME_POSTGRES_ERROR)?;
    wait_for_ready_status(&mut service_process, service_address, StatusCode::OK).await.context(WAIT_RECOVERY_ERROR)?;

    let service_pid = service_process.id().context(PROCESS_ID_ERROR)?;
    let signal_status = Command::new(KILL_COMMAND)
        .args([TERMINATE_SIGNAL, &service_pid.to_string()])
        .status()
        .await
        .context(SEND_SIGNAL_ERROR)?;
    ensure!(signal_status.success(), "sending SIGTERM failed with {signal_status}");

    wait_for_ready_status(&mut service_process, service_address, StatusCode::SERVICE_UNAVAILABLE)
        .await
        .context(WAIT_SHUTDOWN_READINESS_ERROR)?;

    let liveness_response = get_http(service_address, LIVE_PATH).await?;
    ensure!(
        liveness_response.status == StatusCode::OK,
        "/live returned {} during shutdown",
        liveness_response.status
    );

    let exit_status = tokio::time::timeout(Duration::from_secs(15), service_process.wait())
        .await
        .context(SHUTDOWN_TIMEOUT_ERROR)?
        .context(WAIT_EXIT_ERROR)?;

    ensure!(exit_status.success(), "orders_service exited with {exit_status}");

    Ok(())
}

fn service_command(service_address: SocketAddr, postgres_fixture: &PostgresFixture, kafka_fixture: &KafkaFixture) -> Command {
    let mut service_command_builder = Command::new(env!("CARGO_BIN_EXE_orders_service"));
    service_command_builder
        .args([CONFIG_ARGUMENT, concat!(env!("CARGO_MANIFEST_DIR"), "/config/config.yaml")])
        .kill_on_drop(true);

    // Isolate the child from local APP__ overrides while preserving LLVM_PROFILE_FILE.
    for (config_key, _) in std::env::vars_os() {
        if config_key.to_string_lossy().to_ascii_uppercase().starts_with(APP_ENV_PREFIX) {
            service_command_builder.env_remove(config_key);
        }
    }

    let postgres_config = &postgres_fixture.config;

    for config_section in [CONNECTION_SECTION, MIGRATIONS_SECTION] {
        service_command_builder
            .env(format!("APP__DB__{config_section}__HOST"), &postgres_config.host)
            .env(format!("APP__DB__{config_section}__PORT"), postgres_config.port.to_string())
            .env(format!("APP__DB__{config_section}__USER"), &postgres_config.user)
            .env(format!("APP__DB__{config_section}__PASSWORD"), &postgres_config.password)
            .env(format!("APP__DB__{config_section}__DBNAME"), &postgres_config.dbname);
    }

    let kafka_config = kafka_fixture.topic_config();
    service_command_builder
        .env(HTTP_ADDRESS_ENV, service_address.to_string())
        .env(OTEL_ENABLED_ENV, ENV_FALSE)
        .env(SEARCH_ENABLED_ENV, ENV_FALSE)
        .env(DRAIN_DELAY_ENV, DRAIN_DELAY_MS)
        .env(SHUTDOWN_TIMEOUT_ENV, SHUTDOWN_TIMEOUT_MS)
        .env(KAFKA_BROKERS_ENV, kafka_config.brokers)
        .env(KAFKA_TOPIC_ENV, kafka_config.topic)
        .env(KAFKA_RETRY_TOPIC_ENV, kafka_config.retry_topic)
        .env(KAFKA_DLQ_TOPIC_ENV, kafka_config.dlq_topic)
        .env(KAFKA_GROUP_ENV, kafka_config.consumer_group_id)
        .env(KAFKA_RETRY_GROUP_ENV, kafka_config.retry_consumer_group_id)
        .env(KAFKA_PARTITIONS_ENV, kafka_config.topic_partitions.to_string());

    service_command_builder
}

async fn wait_for_ready_status(service_process: &mut Child, service_address: SocketAddr, expected_status: StatusCode) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(exit_status) = service_process.try_wait().context(CHECK_PROCESS_ERROR)? {
                bail!("orders_service exited with {exit_status} before /ready returned {expected_status}");
            }

            let readiness_response = request_http(service_address, READY_PATH).await?;

            if readiness_response.is_some_and(|readiness_response| readiness_response.status == expected_status) {
                return Ok(());
            }

            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .with_context(|| format!("timed out waiting for /ready to return {expected_status}"))?
}

struct HttpResponse {
    status: StatusCode,
    body: String,
}

async fn get_http(service_address: SocketAddr, path: &str) -> Result<HttpResponse> {
    request_http(service_address, path).await?.with_context(|| format!("service unavailable for GET {path}"))
}

async fn request_http(service_address: SocketAddr, path: &str) -> Result<Option<HttpResponse>> {
    let curl_output = Command::new(CURL_COMMAND)
        .args([
            CURL_DISABLE,
            CURL_NO_PROXY,
            ALL_HOSTS,
            CURL_SILENT,
            CURL_SHOW_ERROR,
            CURL_MAX_TIME,
            CURL_TIMEOUT_SECONDS,
            CURL_WRITE_OUT,
            CURL_STATUS_FORMAT,
        ])
        .arg(format!("http://{service_address}{path}"))
        .kill_on_drop(true)
        .output()
        .await
        .with_context(|| format!("run curl for GET {path}"))?;

    if matches!(curl_output.status.code(), Some(7 | 28)) {
        return Ok(None);
    }

    ensure!(curl_output.status.success(), "GET {path}: {}", String::from_utf8_lossy(&curl_output.stderr));

    let http_output = String::from_utf8(curl_output.stdout).with_context(|| format!("read response to GET {path}"))?;

    let (response_body, status_code) = http_output.rsplit_once('\n').with_context(|| format!("extract status from GET {path} response"))?;

    Ok(Some(HttpResponse {
        status: StatusCode::from_bytes(status_code.as_bytes()).with_context(|| format!("parse HTTP status for GET {path}"))?,
        body: response_body.to_owned(),
    }))
}

#[tokio::test]
async fn permanent_forwarding_failure_stops_service_without_committing_offset() -> Result<()> {
    use super::fixtures::SearchFixture;
    use orders_service::infra::kafka::{create_kafka_producer, create_manual_commit_consumer};
    use rdkafka::ClientConfig;
    use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
    use rdkafka::client::DefaultClientContext;
    use rdkafka::message::Message;
    use rdkafka::producer::FutureRecord;

    let (postgres, kafka, search) = tokio::join!(PostgresFixture::start(), KafkaFixture::start(), SearchFixture::start());
    let kafka_config = kafka.topic_config();
    let admin: AdminClient<DefaultClientContext> = ClientConfig::new().set(BOOTSTRAP_SERVERS_KEY, &kafka_config.brokers).create()?;

    // Only the DLQ rejects this record. The original topic accepts it.
    let dlq = NewTopic::new(&kafka_config.dlq_topic, 1, TopicReplication::Fixed(1)).set(MAX_MESSAGE_BYTES_KEY, DLQ_MESSAGE_LIMIT);
    let topic_results = admin.create_topics(&[dlq], &AdminOptions::new()).await?;
    ensure!(matches!(topic_results.as_slice(), [Ok(_)]), "create DLQ: {topic_results:?}");

    let address = TcpListener::bind((LOOPBACK_HOST, 0))?.local_addr()?;
    let mut service = service_command(address, &postgres, &kafka)
        .env(SEARCH_ENABLED_ENV, ENV_TRUE)
        .env(SEARCH_URLS_ENV, &search.config.urls[0])
        .env(KAFKA_TOPIC_ENV, &kafka_config.topic)
        .env(KAFKA_DLQ_TOPIC_ENV, &kafka_config.dlq_topic)
        .env(KAFKA_GROUP_ENV, &kafka_config.consumer_group_id)
        .spawn()?;
    wait_for_ready_status(&mut service, address, StatusCode::OK).await?;

    let producer = create_kafka_producer(&kafka_config)?;
    // Keep the payload larger than the DLQ limit even after LZ4 compression.
    let malformed_payload: Vec<u8> = (0..4096).map(|_| rand::random()).collect();

    producer
        .send(
            FutureRecord::to(&kafka_config.topic).key(INVALID_SEARCH_URL).payload(&malformed_payload),
            Duration::from_secs(5),
        )
        .await
        .map_err(|(error, _)| error)?;

    let exit_status = tokio::time::timeout(Duration::from_secs(25), service.wait()).await??;
    assert_eq!(exit_status.code(), Some(1));

    let replacement = create_manual_commit_consumer(&kafka_config, &kafka_config.consumer_group_id, &kafka_config.topic)?;
    let replayed = tokio::time::timeout(Duration::from_secs(20), replacement.recv()).await??;

    assert_eq!(replayed.payload(), Some(malformed_payload.as_slice()));

    Ok(())
}
