//! Postgres line mapping in the outbox model.

use super::queries::{AGGREGATE_ID_COLUMN, AGGREGATE_TYPE_COLUMN, CREATED_AT_COLUMN, EVENT_TYPE_COLUMN, ID_COLUMN, PAYLOAD_COLUMN, TRACE_CONTEXT_COLUMN};
use std::collections::HashMap;

use tokio_postgres::Row;
use tokio_postgres::types::Json;

use crate::outbox::models::{OutboxEvent, OutboxEventId};

impl TryFrom<&Row> for OutboxEvent {
    type Error = tokio_postgres::Error;

    /// Mapping string `outbox_events`; columns - as in `LOCK_UNPROCESSED_OUTBOX_EVENTS_SQL`.
    fn try_from(outbox_row: &Row) -> Result<Self, Self::Error> {
        let Json(trace_context): Json<HashMap<String, String>> = outbox_row.try_get(TRACE_CONTEXT_COLUMN)?;

        Ok(Self {
            id: OutboxEventId(outbox_row.try_get(ID_COLUMN)?),
            aggregate_type: outbox_row.try_get(AGGREGATE_TYPE_COLUMN)?,
            aggregate_id: outbox_row.try_get(AGGREGATE_ID_COLUMN)?,
            event_type: outbox_row.try_get(EVENT_TYPE_COLUMN)?,
            payload: outbox_row.try_get(PAYLOAD_COLUMN)?,
            trace_context,
            created_at: outbox_row.try_get(CREATED_AT_COLUMN)?,
        })
    }
}
