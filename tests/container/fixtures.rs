//! Containers and test configuration, independent of local stand profiles.

use super::constants::{
    CONNECT_POSTGRES_ERROR, CONTAINER_HOST_ERROR, CREATE_INDEX_ERROR, CREATE_SEARCH_REPOSITORY_ERROR, CREATE_TOPICS_ERROR, DECODE_CONFIG_ERROR,
    DISABLE_SEARCH_SECURITY, DISCOVERY_TYPE_KEY, JAVA_OPTIONS_ENV, KAFKA_TAG, MAPPED_PORT_ERROR, MIGRATE_TEST_DATABASE_ERROR, NO_REBALANCE_DELAY,
    POSTGRES_DB_ENV, POSTGRES_IMAGE, POSTGRES_LISTENING_LOG, POSTGRES_PASSWORD_ENV, POSTGRES_READY, POSTGRES_READY_LOG, POSTGRES_TAG, POSTGRES_USER_ENV,
    READ_CONFIG_ERROR, REBALANCE_DELAY_ENV, SEARCH_HEALTH_PATH, SEARCH_HEAP_OPTIONS, SEARCH_IMAGE, SEARCH_SECURITY_KEY, SEARCH_TAG, SINGLE_NODE_DISCOVERY,
    START_KAFKA_ERROR, START_POSTGRES_ERROR, START_SEARCH_ERROR, TEST_APPLICATION_NAME, TEST_DB_NAME, TEST_DB_PASSWORD, TEST_DB_USER,
};
use std::sync::Arc;
use std::time::Duration;

use orders_service::app::MIGRATOR;
use orders_service::config::{AppConfig, ElasticsearchConfig, KafkaConfig};
use orders_service::infra::kafka::create_kafka_topics_if_not_exist;
use orders_service::orders::repository::OrdersElasticsearchRepository;
use pg_pool::{DbPool, PostgresConfig, PostgresSslMode};
use testcontainers_modules::kafka::apache;
use testcontainers_modules::testcontainers::core::wait::HttpWaitStrategy;
use testcontainers_modules::testcontainers::core::{ContainerPort, WaitFor};
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use testcontainers_modules::testcontainers::{ContainerAsync, GenericImage, Image, ImageExt};
use uuid::Uuid;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(90);

pub(super) fn app_config() -> AppConfig {
    config::Config::builder()
        .add_source(config::File::from_str(include_str!("../../config/config.yaml"), config::FileFormat::Yaml))
        .build()
        .expect(READ_CONFIG_ERROR)
        .try_deserialize()
        .expect(DECODE_CONFIG_ERROR)
}

async fn endpoint(service_container: &ContainerAsync<impl Image>, container_port: ContainerPort) -> (String, u16) {
    (
        service_container.get_host().await.expect(CONTAINER_HOST_ERROR).to_string(),
        service_container.get_host_port_ipv4(container_port).await.expect(MAPPED_PORT_ERROR),
    )
}

pub(super) struct PostgresFixture {
    pub container: ContainerAsync<GenericImage>,
    pub config: PostgresConfig,
}

impl PostgresFixture {
    pub async fn start() -> Self {
        let container_port = ContainerPort::Tcp(5432);
        // Initdb's temporary server only listens to the Unix Socket. TCP opens the main process.
        let database_container = GenericImage::new(POSTGRES_IMAGE, POSTGRES_TAG)
            .with_exposed_port(container_port)
            .with_wait_for(WaitFor::message_on_stderr(POSTGRES_LISTENING_LOG))
            .with_wait_for(WaitFor::message_on_stderr(POSTGRES_READY_LOG))
            .with_env_var(POSTGRES_USER_ENV, TEST_DB_USER)
            .with_env_var(POSTGRES_PASSWORD_ENV, TEST_DB_PASSWORD)
            .with_env_var(POSTGRES_DB_ENV, TEST_DB_NAME)
            .with_startup_timeout(STARTUP_TIMEOUT)
            .start()
            .await
            .expect(START_POSTGRES_ERROR);

        let (container_host, mapped_port) = endpoint(&database_container, container_port).await;
        let postgres_config = PostgresConfig {
            host: container_host,
            port: mapped_port,
            dbname: TEST_DB_NAME.to_owned(),
            user: TEST_DB_USER.to_owned(),
            password: TEST_DB_PASSWORD.to_owned(),
            ssl_mode: PostgresSslMode::Disable,
            ca_cert_path: None,
            max_connections: 8,
            acquire_timeout_ms: 1500,
            connect_timeout_ms: 1000,
            statement_timeout_ms: 0,
        };

        let postgres_fixture = Self {
            container: database_container,
            config: postgres_config,
        };
        eventually(POSTGRES_READY, || async {
            DbPool::connect(&postgres_fixture.config, TEST_APPLICATION_NAME).await.is_ok()
        })
        .await;

        postgres_fixture
    }

    pub async fn migrated() -> Self {
        let postgres_fixture = Self::start().await;
        pg_pool::run_migrations(&postgres_fixture.config, &MIGRATOR, TEST_APPLICATION_NAME)
            .await
            .expect(MIGRATE_TEST_DATABASE_ERROR);

        postgres_fixture
    }

    pub async fn pool(&self) -> Arc<DbPool> {
        Arc::new(DbPool::connect(&self.config, TEST_APPLICATION_NAME).await.expect(CONNECT_POSTGRES_ERROR))
    }
}

pub(super) struct SearchFixture {
    _container: ContainerAsync<GenericImage>,
    pub(super) config: ElasticsearchConfig,
}

impl SearchFixture {
    pub async fn start() -> Self {
        let container_port = ContainerPort::Tcp(9200);
        let elasticsearch_container = GenericImage::new(SEARCH_IMAGE, SEARCH_TAG)
            .with_exposed_port(container_port)
            .with_wait_for(WaitFor::http(
                HttpWaitStrategy::new(SEARCH_HEALTH_PATH).with_port(container_port).with_expected_status_code(200_u16),
            ))
            .with_env_var(DISCOVERY_TYPE_KEY, SINGLE_NODE_DISCOVERY)
            .with_env_var(SEARCH_SECURITY_KEY, DISABLE_SEARCH_SECURITY)
            .with_env_var(JAVA_OPTIONS_ENV, SEARCH_HEAP_OPTIONS)
            .with_startup_timeout(STARTUP_TIMEOUT)
            .start()
            .await
            .expect(START_SEARCH_ERROR);

        let (container_host, mapped_port) = endpoint(&elasticsearch_container, container_port).await;
        let elasticsearch_config = ElasticsearchConfig {
            urls: vec![format!("http://{container_host}:{mapped_port}")],
            number_of_replicas: Some(0),
            request_timeout_ms: 5000,
            ..app_config().elasticsearch
        };
        Self {
            _container: elasticsearch_container,
            config: elasticsearch_config,
        }
    }

    pub async fn create_index(&self) -> OrdersElasticsearchRepository {
        let elasticsearch_config = ElasticsearchConfig {
            orders_index: format!("orders-test-{}", Uuid::now_v7()),
            ..self.config.clone()
        };
        let order_search_repository = OrdersElasticsearchRepository::new(&elasticsearch_config).expect(CREATE_SEARCH_REPOSITORY_ERROR);
        order_search_repository.ensure_index().await.expect(CREATE_INDEX_ERROR);

        order_search_repository
    }
}

pub(super) struct KafkaFixture {
    _container: ContainerAsync<apache::Kafka>,
    brokers: String,
}

impl KafkaFixture {
    pub async fn start() -> Self {
        let kafka_container = apache::Kafka::default()
            .with_jvm_image()
            .with_tag(KAFKA_TAG)
            .with_env_var(REBALANCE_DELAY_ENV, NO_REBALANCE_DELAY)
            .with_startup_timeout(STARTUP_TIMEOUT)
            .start()
            .await
            .expect(START_KAFKA_ERROR);
        // The Apache module advertises a loopback with a dynamic Docker port.
        let (_, mapped_port) = endpoint(&kafka_container, apache::KAFKA_PORT).await;
        Self {
            _container: kafka_container,
            brokers: format!("127.0.0.1:{mapped_port}"),
        }
    }

    pub async fn topics(&self) -> KafkaConfig {
        let kafka_config = self.topic_config();
        create_kafka_topics_if_not_exist(&kafka_config).await.expect(CREATE_TOPICS_ERROR);

        kafka_config
    }

    pub fn topic_config(&self) -> KafkaConfig {
        let topic_prefix = format!("orders-test-{}", Uuid::now_v7());
        KafkaConfig {
            brokers: self.brokers.clone(),
            topic: format!("{topic_prefix}.main"),
            retry_topic: format!("{topic_prefix}.retry"),
            dlq_topic: format!("{topic_prefix}.dlq"),
            consumer_group_id: format!("{topic_prefix}.main-group"),
            retry_consumer_group_id: format!("{topic_prefix}.retry-group"),
            topic_partitions: 1,
            retry_backoff_initial_ms: 20,
            retry_backoff_max_ms: 50,
            retry_max_attempts: 2,
            ..app_config().kafka
        }
    }
}

pub(super) async fn eventually<F, Fut>(wait_condition: &str, mut check_condition: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if check_condition().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {wait_condition}"));
}
