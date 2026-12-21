use super::constants::{
    ACKS_KEY, ALL_REPLICAS, BOOTSTRAP_SERVERS_KEY, CLIENT_ID_KEY, COMPRESSION_KEY, COORDINATOR_LOADING_SUFFIX, CREATE_PRODUCER_ERROR, ENABLED,
    FLUSH_PRODUCER_ERROR, GET_PID_FACILITY, IDEMPOTENCE_KEY, JOIN_FLUSH_ERROR, LZ4_COMPRESSION, MESSAGE_TIMEOUT_KEY, PID_FAILURE_PREFIX,
};
use crate::config::KafkaConfig;
use anyhow::Context;
use rdkafka::ClientConfig;
use rdkafka::client::{ClientContext, DefaultClientContext};
use rdkafka::config::RDKafkaLogLevel;
use rdkafka::producer::{FutureProducer, Producer};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Shared idempotent producer for outbox events and retry/DLQ forwarding.
pub type KafkaProducer = FutureProducer<KafkaProducerContext>;

/// Logs the first expected producer ID retry during startup at info level.
pub struct KafkaProducerContext {
    started_at: Instant,
    startup_window: Duration,
    logged_initial_pid_retry: AtomicBool,
}

impl KafkaProducerContext {
    fn new(startup_window: Duration) -> Self {
        Self {
            started_at: Instant::now(),
            startup_window,
            logged_initial_pid_retry: AtomicBool::new(false),
        }
    }

    /// Downgrade only the first coordinator loading warning during producer startup.
    fn log_level(&self, log_level: RDKafkaLogLevel, facility: &str, log_message: &str, elapsed_since_startup: Duration) -> RDKafkaLogLevel {
        // The first InitProducerId after a broker restart can trigger asynchronous ID block allocation.
        if matches!(log_level, RDKafkaLogLevel::Warning)
            && facility == GET_PID_FACILITY
            && elapsed_since_startup < self.startup_window
            && log_message.contains(PID_FAILURE_PREFIX)
            && log_message.ends_with(COORDINATOR_LOADING_SUFFIX)
            && !self.logged_initial_pid_retry.swap(true, Ordering::Relaxed)
        {
            return RDKafkaLogLevel::Info;
        }

        log_level
    }
}

impl ClientContext for KafkaProducerContext {
    fn log(&self, log_level: RDKafkaLogLevel, facility: &str, log_message: &str) {
        DefaultClientContext.log(
            self.log_level(log_level, facility, log_message, self.started_at.elapsed()),
            facility,
            log_message,
        );
    }
}

/// Creates the process-wide idempotent producer (`acks=all`). librdkafka requests a producer ID in the background.
///
/// # Errors
/// librdkafka rejected the producer's configuration.
pub fn create_kafka_producer(kafka_config: &KafkaConfig) -> anyhow::Result<KafkaProducer> {
    ClientConfig::new()
        .set(BOOTSTRAP_SERVERS_KEY, &kafka_config.brokers)
        .set(CLIENT_ID_KEY, &kafka_config.client_id)
        .set(IDEMPOTENCE_KEY, ENABLED)
        .set(ACKS_KEY, ALL_REPLICAS)
        .set(COMPRESSION_KEY, LZ4_COMPRESSION)
        .set(MESSAGE_TIMEOUT_KEY, kafka_config.message_timeout_ms.to_string())
        .create_with_context(KafkaProducerContext::new(Duration::from_millis(kafka_config.message_timeout_ms)))
        .context(CREATE_PRODUCER_ERROR)
}

/// Flush buffered records after all publishers have stopped.
pub async fn flush_kafka_producer(kafka_producer: &KafkaProducer, flush_timeout: Duration) -> anyhow::Result<()> {
    // Run the blocking flush outside the async executor.
    let kafka_producer = kafka_producer.clone();

    tokio::task::spawn_blocking(move || kafka_producer.flush(flush_timeout))
        .await
        .context(JOIN_FLUSH_ERROR)?
        .context(FLUSH_PRODUCER_ERROR)
}

#[cfg(test)]
use super::retry_until_success;

#[cfg(test)]
#[path = "../../../tests/unit/kafka_utils.rs"]
mod tests;
