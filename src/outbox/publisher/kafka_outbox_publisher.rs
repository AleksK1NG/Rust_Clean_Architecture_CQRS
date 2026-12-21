//! Publish outbox events to Kafka and await broker acknowledgements.

use super::constants::{AWAIT_DELIVERY_ERROR, DELIVER_EVENT_ERROR, ENQUEUE_EVENT_ERROR, SERIALIZE_PAYLOAD_ERROR};
use async_trait::async_trait;
use rdkafka::message::{Header, OwnedHeaders};
use rdkafka::producer::{DeliveryFuture, FutureRecord};
use tracing::{Instrument, Span};
use tracing_opentelemetry::OpenTelemetrySpanExt;

use crate::config::KafkaConfig;
use crate::infra::kafka::{AGGREGATE_TYPE_HEADER, EVENT_ID_HEADER, EVENT_TYPE_HEADER, KafkaProducer};
use crate::infra::observability::{current_trace_context, extract_trace_context};
use crate::outbox::errors::OutboxError;
use crate::outbox::models::OutboxEvent;
use crate::outbox::publisher::utils::publish_error;
use crate::outbox::publisher_traits::OutboxPublisher;

/// Use the aggregate ID as the Kafka key to route events for an order to the same partition.
pub struct KafkaOutboxPublisher {
    kafka_producer: KafkaProducer,
    topic: String,
}

impl KafkaOutboxPublisher {
    /// Reuse the producer shared by the relay and the Kafka consumers.
    pub fn new(kafka_producer: KafkaProducer, kafka_config: &KafkaConfig) -> Self {
        Self {
            kafka_producer,
            topic: kafka_config.topic.clone(),
        }
    }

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
}

#[async_trait]
impl OutboxPublisher for KafkaOutboxPublisher {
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
}
