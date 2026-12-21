// Kafka message headers.
pub const EVENT_ID_HEADER: &str = "event_id";
pub const EVENT_TYPE_HEADER: &str = "event_type";
pub const AGGREGATE_TYPE_HEADER: &str = "aggregate_type";
pub(super) const TRACEPARENT_HEADER: &str = "traceparent";
pub(super) const TRACESTATE_HEADER: &str = "tracestate";
pub(super) const ERROR_HEADER: &str = "error";
pub(super) const SOURCE_TOPIC_HEADER: &str = "source_topic";
pub const RETRY_COUNT_HEADER: &str = "retry_count";

// Consumer.
pub(super) const BOOTSTRAP_SERVERS_KEY: &str = "bootstrap.servers";
pub(super) const CLIENT_ID_KEY: &str = "client.id";
pub(super) const GROUP_ID_KEY: &str = "group.id";
pub(super) const OFFSET_RESET_KEY: &str = "auto.offset.reset";
pub(super) const AUTO_COMMIT_KEY: &str = "enable.auto.commit";
pub(super) const DISABLED: &str = "false";
pub(super) const AUTO_OFFSET_STORE_KEY: &str = "enable.auto.offset.store";
pub(super) const CREATE_CONSUMER_ERROR: &str = "create kafka consumer";

// Producer.
pub(super) const GET_PID_FACILITY: &str = "GETPID";
pub(super) const PID_FAILURE_PREFIX: &str = "Failed to acquire idempotence PID from broker ";
pub(super) const COORDINATOR_LOADING_SUFFIX: &str = ": Broker: Coordinator load in progress: retrying";
pub(super) const IDEMPOTENCE_KEY: &str = "enable.idempotence";
pub(super) const ENABLED: &str = "true";
pub(super) const ACKS_KEY: &str = "acks";
pub(super) const ALL_REPLICAS: &str = "all";
pub(super) const COMPRESSION_KEY: &str = "compression.type";
pub(super) const LZ4_COMPRESSION: &str = "lz4";
pub(super) const MESSAGE_TIMEOUT_KEY: &str = "message.timeout.ms";
pub(super) const CREATE_PRODUCER_ERROR: &str = "create kafka producer";
pub(super) const JOIN_FLUSH_ERROR: &str = "join kafka producer flush task";
pub(super) const FLUSH_PRODUCER_ERROR: &str = "flush kafka producer";

// Retry.
pub(super) const AWAIT_FORWARD_ERROR: &str = "await forwarded message delivery";
pub(super) const DELIVER_FORWARD_ERROR: &str = "deliver forwarded message";
pub(super) const ENQUEUE_FORWARD_ERROR: &str = "enqueue forwarded message";

// Topics.
pub(super) const CREATE_ADMIN_ERROR: &str = "create kafka admin client";
pub(super) const CREATE_TOPICS_ERROR: &str = "create kafka topics";
