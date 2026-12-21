use super::constants::{
    AUTO_COMMIT_KEY, AUTO_OFFSET_STORE_KEY, BOOTSTRAP_SERVERS_KEY, CLIENT_ID_KEY, CREATE_CONSUMER_ERROR, DISABLED, EVENT_ID_HEADER, GROUP_ID_KEY,
    OFFSET_RESET_KEY, RETRY_COUNT_HEADER,
};
use super::headers::{find_kafka_header_by_key, find_trace_context};
use crate::config::KafkaConfig;
use crate::infra::observability::extract_trace_context;
use anyhow::Context;
use rdkafka::ClientConfig;
use rdkafka::consumer::{CommitMode, Consumer, StreamConsumer};
use rdkafka::message::{BorrowedMessage, Message};
use tracing_opentelemetry::OpenTelemetrySpanExt;

/// Subscribe with automatic commits and automatic offset storage disabled.
pub fn create_manual_commit_consumer(kafka_config: &KafkaConfig, consumer_group_id: &str, kafka_topic: &str) -> anyhow::Result<StreamConsumer> {
    let kafka_consumer: StreamConsumer = ClientConfig::new()
        .set(BOOTSTRAP_SERVERS_KEY, &kafka_config.brokers)
        .set(CLIENT_ID_KEY, &kafka_config.client_id)
        .set(GROUP_ID_KEY, consumer_group_id)
        .set(OFFSET_RESET_KEY, &kafka_config.auto_offset_reset)
        .set(AUTO_COMMIT_KEY, DISABLED)
        .set(AUTO_OFFSET_STORE_KEY, DISABLED)
        .create()
        .context(CREATE_CONSUMER_ERROR)?;

    kafka_consumer.subscribe(&[kafka_topic]).with_context(|| format!("subscribe kafka consumer to {kafka_topic}"))?;

    Ok(kafka_consumer)
}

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

/// Commit only after processing or forwarding. An interrupted commit can cause redelivery.
pub fn commit_message(kafka_consumer: &StreamConsumer, kafka_message: &BorrowedMessage<'_>) {
    if let Err(kafka_error) = kafka_consumer.commit_message(kafka_message, CommitMode::Async) {
        tracing::error!(
            topic = kafka_message.topic(),
            partition = kafka_message.partition(),
            offset = kafka_message.offset(),
            error = %kafka_error,
            "Kafka consumer commit failed"
        );
    }
}
