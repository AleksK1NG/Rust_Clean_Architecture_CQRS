use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::order_event::decode_order_event;
use rdkafka::consumer::StreamConsumer;
use rdkafka::message::{BorrowedMessage, Message};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

use crate::config::KafkaConfig;
use crate::infra::kafka::{
    KafkaProducer, RETRY_COUNT_HEADER, commit_message, create_manual_commit_consumer, find_kafka_header_by_key, forward_message, message_process_span,
    retry_until_success,
};

use crate::orders::ports::OrderProjectionRepository;

/// Consumer of the main or retry-topic of the search projection.
pub struct OrdersEventsConsumer {
    consumer: StreamConsumer,
    producer: KafkaProducer,
    projection_repository: Arc<dyn OrderProjectionRepository>,
    config: KafkaConfig,
    is_retry: bool,
}

impl OrdersEventsConsumer {
    /// Use independent consumer groups for the main and retry topics.
    pub fn pair(
        kafka_config: &KafkaConfig,
        kafka_producer: &KafkaProducer,
        projection_repository: Arc<dyn OrderProjectionRepository>,
    ) -> anyhow::Result<[Self; 2]> {
        let main_consumer = create_manual_commit_consumer(kafka_config, &kafka_config.consumer_group_id, &kafka_config.topic)?;
        let retry_consumer = create_manual_commit_consumer(kafka_config, &kafka_config.retry_consumer_group_id, &kafka_config.retry_topic)?;

        Ok([
            Self {
                consumer: main_consumer,
                producer: kafka_producer.clone(),
                projection_repository: Arc::clone(&projection_repository),
                config: kafka_config.clone(),
                is_retry: false,
            },
            Self {
                consumer: retry_consumer,
                producer: kafka_producer.clone(),
                projection_repository,
                config: kafka_config.clone(),
                is_retry: true,
            },
        ])
    }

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

    /// Subtract the time already spent in the retry topic.
    fn retry_delay(&self, kafka_message: &BorrowedMessage<'_>, retry_count: u32) -> Duration {
        let retry_backoff = self
            .config
            .retry_backoff_initial()
            .saturating_mul(2_u32.saturating_pow(retry_count.saturating_sub(1)))
            .min(self.config.retry_backoff_max())
            .mul_f64(rand::random_range(0.5..=1.0));

        let time_since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let message_age = kafka_message
            .timestamp()
            .to_millis()
            .and_then(|message_timestamp_ms| u64::try_from(message_timestamp_ms).ok())
            .map_or(Duration::ZERO, |message_timestamp_ms| {
                time_since_epoch.saturating_sub(Duration::from_millis(message_timestamp_ms))
            });

        retry_backoff.saturating_sub(message_age)
    }

    /// Wait for the broker’s confirmation before allowing the offset commit.
    async fn forward(
        &self,
        shutdown_token: &CancellationToken,
        kafka_message: &BorrowedMessage<'_>,
        destination_topic: &str,
        error: &impl std::fmt::Display,
        retry_count: u32,
    ) -> anyhow::Result<bool> {
        tracing::warn!(topic = destination_topic, retry_count, %error, "forwarding failed orders event");

        let delivery_result = retry_until_success(shutdown_token, self.config.retry_backoff_initial(), self.config.retry_backoff_max(), || {
            forward_message(&self.producer, kafka_message, destination_topic, error, retry_count)
        })
        .await;
        if let Err(delivery_error) = &delivery_result {
            tracing::error!(
                topic = kafka_message.topic(),
                partition = kafka_message.partition(),
                offset = kafka_message.offset(),
                target_topic = destination_topic,
                error = ?delivery_error,
                "permanent Kafka forwarding failure, leaving offset uncommitted"
            );
        }

        delivery_result
    }
}
