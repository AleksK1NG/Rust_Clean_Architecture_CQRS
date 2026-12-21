CREATE TABLE outbox_events (
    id uuid PRIMARY KEY,
    aggregate_type text NOT NULL,
    aggregate_id uuid NOT NULL,
    event_type text NOT NULL,
    payload jsonb NOT NULL,
    trace_context jsonb NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now(),
    processed_at timestamptz
);

CREATE INDEX outbox_events_unprocessed_idx ON outbox_events (id) WHERE processed_at IS NULL;
CREATE INDEX outbox_events_processed_at_idx ON outbox_events (processed_at) WHERE processed_at IS NOT NULL;
