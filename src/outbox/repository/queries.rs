pub const INSERT_OUTBOX_EVENT_SQL: &str = "\
    INSERT INTO outbox_events (id, aggregate_type, aggregate_id, event_type, payload, trace_context) \
    VALUES ($1, $2, $3, $4, $5, $6)";

/// Lock a batch of pending events and skip rows held by other relays.
pub const LOCK_UNPROCESSED_OUTBOX_EVENTS_SQL: &str = "\
    SELECT id, aggregate_type, aggregate_id, event_type, payload, trace_context, created_at \
    FROM outbox_events \
    WHERE processed_at IS NULL \
    ORDER BY id \
    LIMIT $1 \
    FOR UPDATE SKIP LOCKED";

pub const MARK_OUTBOX_EVENTS_PROCESSED_BY_IDS_SQL: &str = "\
    UPDATE outbox_events SET processed_at = now() WHERE id = ANY($1)";

/// Delete expired events without waiting for another cleanup worker.
pub const DELETE_OUTBOX_EVENTS_PROCESSED_BEFORE_SQL: &str = "\
    DELETE FROM outbox_events \
    WHERE id IN ( \
        SELECT id FROM outbox_events \
        WHERE processed_at < $1 \
        LIMIT $2 \
        FOR UPDATE SKIP LOCKED \
    )";

// Mappers.
pub(super) const TRACE_CONTEXT_COLUMN: &str = "trace_context";
pub(super) const ID_COLUMN: &str = "id";
pub(super) const AGGREGATE_TYPE_COLUMN: &str = "aggregate_type";
pub(super) const AGGREGATE_ID_COLUMN: &str = "aggregate_id";
pub(super) const EVENT_TYPE_COLUMN: &str = "event_type";
pub(super) const PAYLOAD_COLUMN: &str = "payload";
pub(super) const CREATED_AT_COLUMN: &str = "created_at";
