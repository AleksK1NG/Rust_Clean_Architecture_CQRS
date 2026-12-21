use super::KafkaProducer;
use super::constants::{
    AWAIT_FORWARD_ERROR, DELIVER_FORWARD_ERROR, ENQUEUE_FORWARD_ERROR, ERROR_HEADER, RETRY_COUNT_HEADER, SOURCE_TOPIC_HEADER, TRACEPARENT_HEADER,
    TRACESTATE_HEADER,
};
use crate::infra::observability::current_trace_context;
use anyhow::anyhow;
use rdkafka::error::{KafkaError, RDKafkaErrorCode};
use rdkafka::message::{BorrowedMessage, Header, Headers, Message, OwnedHeaders};
use rdkafka::producer::FutureRecord;
use std::fmt::Display;
use std::future::Future;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Return false on cancellation. A record rejected permanently must stay uncommitted.
pub async fn retry_until_success<OperationFuture>(
    shutdown_token: &CancellationToken,
    backoff_initial: Duration,
    backoff_max: Duration,
    mut retry_operation: impl FnMut() -> OperationFuture,
) -> anyhow::Result<bool>
where
    OperationFuture: Future<Output = anyhow::Result<()>>,
{
    let mut retry_backoff = backoff_initial;
    let mut attempt_number: u64 = 0;

    loop {
        attempt_number += 1;

        tokio::select! {
            biased;

            () = shutdown_token.cancelled() => return Ok(false),

            operation_result = retry_operation() => match operation_result {
                Ok(()) => return Ok(true),
                Err(error) if permanent_delivery_failure(&error) => return Err(error),
                Err(_) => {}
            },
        }

        // Vary the delay across replicas after a broker failure.
        let retry_delay = retry_backoff.mul_f64(rand::random_range(0.5..=1.0));
        tracing::debug!(attempt = attempt_number, delay_ms = retry_delay.as_millis(), "kafka operation will be retried");

        tokio::select! {
            biased;

            () = shutdown_token.cancelled() => return Ok(false),

            () = tokio::time::sleep(retry_delay) => {}
        }

        retry_backoff = retry_backoff.saturating_mul(2).min(backoff_max);
    }
}

fn permanent_delivery_failure(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<KafkaError>().and_then(KafkaError::rdkafka_error_code),
        Some(
            RDKafkaErrorCode::MessageSizeTooLarge
                | RDKafkaErrorCode::MessageBatchTooLarge
                | RDKafkaErrorCode::InvalidTopic
                | RDKafkaErrorCode::TopicAuthorizationFailed
        )
    )
}

/// Preserve the key and payload across retries. Await delivery before committing the source offset.
pub async fn forward_message(
    kafka_producer: &KafkaProducer,
    kafka_message: &BorrowedMessage<'_>,
    destination_topic: &str,
    error: &impl Display,
    retry_count: u32,
) -> anyhow::Result<()> {
    let error_message = error.to_string();
    let retry_count_header = retry_count.to_string();

    let trace_context = current_trace_context();

    // Replace retry metadata instead of accumulating headers on every attempt.
    let source_headers = kafka_message
        .headers()
        .into_iter()
        .flat_map(|source_message_headers| source_message_headers.iter())
        .filter(|kafka_header| ![TRACEPARENT_HEADER, TRACESTATE_HEADER, ERROR_HEADER, SOURCE_TOPIC_HEADER, RETRY_COUNT_HEADER].contains(&kafka_header.key));

    let retry_headers = source_headers
        .fold(OwnedHeaders::new(), |retry_headers, kafka_header| retry_headers.insert(kafka_header))
        .insert(Header {
            key: ERROR_HEADER,
            value: Some(&error_message),
        })
        .insert(Header {
            key: SOURCE_TOPIC_HEADER,
            value: Some(kafka_message.topic()),
        })
        .insert(Header {
            key: RETRY_COUNT_HEADER,
            value: Some(&retry_count_header),
        });

    // Omit empty trace state when forwarding.
    let forwarded_headers = trace_context.iter().filter(|(_, trace_header_value)| !trace_header_value.is_empty()).fold(
        retry_headers,
        |forwarded_headers, (trace_header_key, trace_header_value)| {
            forwarded_headers.insert(Header {
                key: trace_header_key,
                value: Some(trace_header_value),
            })
        },
    );

    let mut forwarded_record = FutureRecord::<[u8], [u8]>::to(destination_topic).headers(forwarded_headers);

    if let Some(message_key) = kafka_message.key() {
        forwarded_record = forwarded_record.key(message_key);
    }

    if let Some(message_payload) = kafka_message.payload() {
        forwarded_record = forwarded_record.payload(message_payload);
    }

    let forward_result = match kafka_producer.send_result(forwarded_record) {
        Ok(delivery_future) => delivery_future
            .await
            .map_err(|forward_error| anyhow!(forward_error).context(AWAIT_FORWARD_ERROR))
            .and_then(|delivery_result| delivery_result.map(drop).map_err(|(forward_error, _)| anyhow!(forward_error).context(DELIVER_FORWARD_ERROR))),
        Err((forward_error, _)) => Err(anyhow!(forward_error).context(ENQUEUE_FORWARD_ERROR)),
    };

    if let Err(forward_error) = &forward_result {
        tracing::error!(
            target_topic = destination_topic,
            error = format!("{forward_error:#}"),
            "Kafka message forwarding failed"
        );
    }

    forward_result
}
