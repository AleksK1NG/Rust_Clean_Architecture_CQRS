// Db pool.
pub(super) const ENABLE_READ_ONLY_SQL: &str = "SET default_transaction_read_only TO on";
pub(super) const READ_ONLY_SETTING_SQL: &str = "SHOW transaction_read_only";
pub(super) const STATEMENT_TIMEOUT_SQL: &str = "SHOW statement_timeout";
pub(super) const SET_DATABASE_READ_ONLY_SQL: &str = "ALTER DATABASE orders SET default_transaction_read_only TO on";
pub(super) const CREATE_BATCH_TABLE_SQL: &str = "CREATE TABLE batch_test (id INT PRIMARY KEY)";
pub(super) const INSERT_BATCH_ROW_SQL: &str = "INSERT INTO batch_test (id) VALUES ($1)";
pub(super) const INSERT_BATCH_ROWS_SQL: &str = "INSERT INTO batch_test (id)
         SELECT id FROM UNNEST($1::int[]) AS batch(id)
         ON CONFLICT (id) DO NOTHING RETURNING id";
pub(super) const COPY_IN_SQL: &str = "COPY batch_test FROM STDIN";
pub(super) const SELECT_BATCH_ROWS_SQL: &str = "SELECT id FROM batch_test ORDER BY id";
pub(super) const COPY_OUT_SQL: &str = "COPY (SELECT id FROM batch_test ORDER BY id) TO STDOUT";

// Orders flow.
pub(super) const UPDATE_UNKNOWN_ORDER_STATUS_SQL: &str = "UPDATE orders SET status = 'future_order_status' WHERE id = $1 RETURNING *";
pub(super) const REMOVE_CONFIRMATION_TIME_SQL: &str = "UPDATE orders SET milestones = milestones - 'confirmed_at' WHERE id = $1";
pub(super) const INSERT_UNKNOWN_BILLING_SQL: &str = "INSERT INTO billing_operations (id, order_id, kind, status, amount, currency)
                            VALUES ($1, $2, 'payment', $3, 100, 'USD') RETURNING *";
pub(super) const COUNT_CUSTOMER_ORDERS_SQL: &str = "SELECT count(*) FROM orders WHERE customer_id = $1";
pub(super) const SELECT_ORDER_EVENTS_SQL: &str = "SELECT payload->>'version', event_type FROM outbox_events WHERE aggregate_id=$1 ORDER BY id";
pub(super) const COUNT_BILLING_OPERATIONS_SQL: &str = "SELECT count(*) FROM billing_operations WHERE order_id = $1";
pub(super) const REJECT_CREATED_EVENT_SQL: &str =
    "ALTER TABLE outbox_events ADD CONSTRAINT reject_order_created CHECK (event_type <> 'order.created') NOT VALID";
pub(super) const ALLOW_CREATED_EVENT_SQL: &str = "ALTER TABLE outbox_events DROP CONSTRAINT reject_order_created";
pub(super) const CORRUPT_ORDER_TOTAL_SQL: &str = "UPDATE orders SET total = total + 1 WHERE id = $1";
pub(super) const CHECK_PAUSED_SQL: &str = "SELECT next_check_at = 'infinity' AND lock_id IS NULL FROM billing_operations WHERE id = $1";
pub(super) const HIDE_ORDERS_TABLE_SQL: &str = "ALTER TABLE orders RENAME TO unavailable_orders";
pub(super) const RESTORE_ORDERS_TABLE_SQL: &str = "ALTER TABLE unavailable_orders RENAME TO orders";
pub(super) const COUNT_ORDERS_AND_EVENTS_SQL: &str = "SELECT (SELECT count(*) FROM orders), (SELECT count(*) FROM outbox_events)";
pub(super) const CORRUPT_BILLING_AMOUNT_SQL: &str = "UPDATE billing_operations SET amount = amount + 1 WHERE id = $1";

pub(super) const CREATION_IS_ATOMIC_SQL: &str = "
    SELECT orders.xmin = delivery.xmin AND orders.xmin = event.xmin
    FROM orders
    JOIN order_delivery_details delivery ON delivery.order_id = orders.id
    JOIN outbox_events event ON event.aggregate_id = orders.id
    WHERE orders.id = $1 AND event.event_type = 'order.created'
";

pub(super) const PAYMENT_IS_ATOMIC_SQL: &str = "
    SELECT orders.xmin = payment.xmin AND orders.xmin = event.xmin
    FROM orders
    JOIN billing_operations payment ON payment.order_id = orders.id
    JOIN outbox_events event ON event.aggregate_id = orders.id
    WHERE payment.id = $1 AND event.event_type = 'order.payment_requested'
";

// Outbox pg repository.
pub(super) const FIND_EVENT_SQL: &str =
    "SELECT aggregate_type, event_type, aggregate_id, payload, processed_at IS NULL AS unprocessed FROM outbox_events WHERE id = $1";
pub(super) const AGGREGATE_TYPE_COLUMN: &str = "aggregate_type";
pub(super) const EVENT_TYPE_COLUMN: &str = "event_type";
pub(super) const AGGREGATE_ID_COLUMN: &str = "aggregate_id";
pub(super) const PAYLOAD_COLUMN: &str = "payload";
pub(super) const UNPROCESSED_COLUMN: &str = "unprocessed";

// Outbox relay.
pub(super) const EXPIRE_EVENT_SQL: &str = "UPDATE outbox_events SET processed_at = now() - interval '2 days' WHERE id = $1";
pub(super) const CHECK_PROCESSED_SQL: &str = "SELECT processed_at IS NOT NULL FROM outbox_events WHERE id = $1";
