//! Create topics before consumers subscribe.

use super::constants::{BOOTSTRAP_SERVERS_KEY, CLIENT_ID_KEY, CREATE_ADMIN_ERROR, CREATE_TOPICS_ERROR};
use std::time::Duration;

use anyhow::Context;
use rdkafka::ClientConfig;
use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::client::DefaultClientContext;
use rdkafka::types::RDKafkaErrorCode;

use crate::config::KafkaConfig;

/// Maximum time the broker waits for topic creation.
const CREATE_TOPICS_TIMEOUT: Duration = Duration::from_secs(10);

/// Creates service topics (main, retry, DLQ), if they do not already exist.
///
/// Subscribing before creation can produce `UnknownTopicOrPartition`.
///
/// # Errors
/// Returns broker errors other than `TopicAlreadyExists`.
pub async fn create_kafka_topics_if_not_exist(kafka_config: &KafkaConfig) -> anyhow::Result<()> {
    let admin_client: AdminClient<DefaultClientContext> = ClientConfig::new()
        .set(BOOTSTRAP_SERVERS_KEY, &kafka_config.brokers)
        .set(CLIENT_ID_KEY, &kafka_config.client_id)
        .create()
        .context(CREATE_ADMIN_ERROR)?;

    let kafka_topics: Vec<NewTopic<'_>> = [&kafka_config.topic, &kafka_config.retry_topic, &kafka_config.dlq_topic]
        .into_iter()
        .map(|kafka_topic| {
            NewTopic::new(
                kafka_topic,
                kafka_config.topic_partitions,
                TopicReplication::Fixed(kafka_config.topic_replication_factor),
            )
        })
        .collect();

    let topic_results = admin_client
        .create_topics(&kafka_topics, &AdminOptions::new().operation_timeout(Some(CREATE_TOPICS_TIMEOUT)))
        .await
        .context(CREATE_TOPICS_ERROR)?;

    for topic_result in topic_results {
        match topic_result {
            Ok(kafka_topic) => tracing::info!(topic = kafka_topic, partitions = kafka_config.topic_partitions, "kafka topic created"),
            Err((_, RDKafkaErrorCode::TopicAlreadyExists)) => {}
            Err((kafka_topic, error_code)) => {
                tracing::error!(topic = kafka_topic, error = %error_code, "kafka topic creation failed");
                anyhow::bail!("create kafka topic {kafka_topic}: {error_code}");
            }
        }
    }

    Ok(())
}
