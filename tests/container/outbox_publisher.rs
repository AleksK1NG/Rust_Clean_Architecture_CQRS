use super::constants::{BOOTSTRAP_SERVERS_KEY, CONFIRMED_EVENT, CREATED_EVENT, MAX_MESSAGE_BYTES_KEY, ORDER_AGGREGATE_TYPE};
use super::fixtures::KafkaFixture;
use chrono::Utc;
use orders_service::infra::kafka::{create_kafka_producer, create_manual_commit_consumer, find_kafka_header_by_key};
use orders_service::outbox::errors::OutboxError;
use orders_service::outbox::models::{OutboxEvent, OutboxEventId};
use orders_service::outbox::publisher::kafka_outbox_publisher::KafkaOutboxPublisher;
use orders_service::outbox::publisher_traits::OutboxPublisher;
use rdkafka::ClientConfig;
use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::client::DefaultClientContext;
use rdkafka::error::{KafkaError, RDKafkaErrorCode};
use rdkafka::message::Message;
use serde_json::json;
use std::time::Duration;
use uuid::Uuid;

fn order_event(order_id: Uuid, event_type: &str, version: u64) -> OutboxEvent {
    OutboxEvent {
        id: OutboxEventId::new_v7(),
        aggregate_id: order_id,
        aggregate_type: ORDER_AGGREGATE_TYPE.to_owned(),
        event_type: event_type.to_owned(),
        payload: json!({"id": order_id, "version": version}),
        trace_context: Default::default(),
        created_at: Utc::now(),
    }
}

#[tokio::test]
async fn publisher_preserves_order_key_event_headers_and_payload_for_each_record() -> anyhow::Result<()> {
    let kafka = KafkaFixture::start().await;
    let config = kafka.topics().await;
    let publisher = KafkaOutboxPublisher::new(create_kafka_producer(&config)?, &config);
    let consumer = create_manual_commit_consumer(&config, &config.consumer_group_id, &config.topic)?;

    let order_id = Uuid::now_v7();
    let events = [order_event(order_id, CREATED_EVENT, 1), order_event(order_id, CONFIRMED_EVENT, 2)];

    publisher.publish_outbox_events(&events).await?;

    for event in events {
        let record = tokio::time::timeout(Duration::from_secs(20), consumer.recv()).await??;

        assert_eq!(record.key(), Some(order_id.to_string().as_bytes()));
        assert_eq!(find_kafka_header_by_key(&record, "event_id"), Some(event.id.to_string()));
        assert_eq!(find_kafka_header_by_key(&record, "event_type"), Some(event.event_type));
        assert_eq!(find_kafka_header_by_key(&record, "aggregate_type").as_deref(), Some("order"));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(record.payload().unwrap())?, event.payload);
    }

    Ok(())
}

#[tokio::test]
async fn publisher_reports_a_record_rejected_by_the_broker() -> anyhow::Result<()> {
    let kafka = KafkaFixture::start().await;
    let config = kafka.topic_config();
    let admin: AdminClient<DefaultClientContext> = ClientConfig::new().set(BOOTSTRAP_SERVERS_KEY, &config.brokers).create()?;
    let topic = NewTopic::new(&config.topic, 1, TopicReplication::Fixed(1)).set(MAX_MESSAGE_BYTES_KEY, "1024");

    let created_topics = admin.create_topics(&[topic], &AdminOptions::new()).await?;
    assert!(matches!(created_topics.as_slice(), [Ok(_)]), "{created_topics:?}");

    let publisher = KafkaOutboxPublisher::new(create_kafka_producer(&config)?, &config);

    let mut event = order_event(Uuid::now_v7(), CREATED_EVENT, 1);

    // Random UUIDs keep the payload above the topic limit even after LZ4 compression.
    event.payload["items"] = json!((0..256).map(|_| Uuid::new_v4()).collect::<Vec<_>>());

    let publication = publisher.publish_outbox_events(&[event]).await;

    let OutboxError::Internal(cause) = publication.unwrap_err();
    let broker_error = cause.downcast_ref::<KafkaError>().unwrap();
    assert_eq!(broker_error.rdkafka_error_code(), Some(RDKafkaErrorCode::MessageSizeTooLarge));

    Ok(())
}
