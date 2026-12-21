//! SQL for order storage and billing.

pub const INSERT_ORDER_SQL: &str = "
    INSERT INTO orders (id, customer_id, status, version, checkout, milestones, items, total, currency, created_at, updated_at)
    VALUES ($1, $2, $3, $4, $9, $10, $5, $6, $7, $8, $8)
";

pub const INSERT_DELIVERY_SQL: &str = "INSERT INTO order_delivery_details (order_id, details) VALUES ($1, $2)";
pub const GET_DELIVERY_SQL: &str = "SELECT details FROM order_delivery_details WHERE order_id = $1";

pub const GET_ORDER_BY_ID_SQL: &str = "
    SELECT id, customer_id, status, version, checkout, milestones, items, total, currency, created_at, updated_at
    FROM orders
    WHERE id = $1
";

pub const GET_ORDER_BY_ID_FOR_UPDATE_SQL: &str = "
    SELECT id, customer_id, status, version, checkout, milestones, items, total, currency, created_at, updated_at
    FROM orders
    WHERE id = $1
    FOR UPDATE
";

pub const LIST_ORDERS_BY_CUSTOMER_ID_SQL: &str = "
    SELECT id, customer_id, status, version, checkout, milestones, items, total, currency, created_at, updated_at
    FROM orders
    WHERE customer_id = $1 AND ($2::uuid IS NULL OR id < $2)
      AND (NOT $3::boolean OR status NOT IN ('cancelled', 'completed'))
    ORDER BY id DESC LIMIT $4
";

pub const UPDATE_ORDER_STATUS_BY_ID_SQL: &str = "
    UPDATE orders
    SET status = $2,
        version = $3,
        updated_at = $4,
        milestones = $5
    WHERE id = $1
";

pub const INSERT_BILLING_OPERATION_SQL: &str = "
    INSERT INTO billing_operations (id, order_id, kind, status, payment_id, amount, currency, order_version)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
";

pub const GET_BILLING_OPERATION_BY_ORDER_ID_AND_OPERATION_ID_SQL: &str = "
    SELECT id, order_id, kind, status, payment_id, amount, currency, order_version
    FROM billing_operations
    WHERE order_id = $1 AND id = $2
";

pub const GET_SUCCESSFUL_PAYMENT_ID_BY_ORDER_ID_SQL: &str = "
    SELECT id
    FROM billing_operations
    WHERE order_id = $1 AND kind = 'payment' AND status = 'succeeded'
";

pub const CLAIM_NEXT_PENDING_BILLING_OPERATION_SQL: &str = "
    UPDATE billing_operations
    SET lock_id = $1,
        locked_until = now() + $2::bigint * interval '1 millisecond'
    WHERE id = (
        SELECT id
        FROM billing_operations
        WHERE status = 'pending'
          AND next_check_at <= now()
          AND (locked_until IS NULL OR locked_until <= now())
        ORDER BY next_check_at, id
        LIMIT 1
        FOR UPDATE SKIP LOCKED
    )
    RETURNING id, order_id, kind, status,
              payment_id, amount, currency, order_version
";

pub const PAUSE_BILLING_OPERATION_SQL: &str = "
    UPDATE billing_operations
    SET next_check_at = 'infinity', lock_id = NULL, locked_until = NULL
    WHERE id = $1 AND lock_id = $2 AND status = 'pending'
";

pub const FINISH_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL: &str = "
    UPDATE billing_operations
    SET status = $3, lock_id = NULL, locked_until = NULL
    WHERE id = $1 AND lock_id = $2 AND status = 'pending'
";

pub const RESCHEDULE_BILLING_OPERATION_BY_ID_AND_LOCK_ID_SQL: &str = "
    UPDATE billing_operations
    SET next_check_at = now() + $3::bigint * interval '1 millisecond',
        lock_id = NULL, locked_until = NULL
    WHERE id = $1 AND lock_id = $2 AND status = 'pending'
";

// Billing repository.
pub(super) const ID_COLUMN: &str = "id";

// Mappers.
pub(super) const CUSTOMER_ID_COLUMN: &str = "customer_id";
pub(super) const STATUS_COLUMN: &str = "status";
pub(super) const VERSION_COLUMN: &str = "version";
pub(super) const ITEMS_COLUMN: &str = "items";
pub(super) const TOTAL_COLUMN: &str = "total";
pub(super) const CURRENCY_COLUMN: &str = "currency";
pub(super) const CREATED_AT_COLUMN: &str = "created_at";
pub(super) const UPDATED_AT_COLUMN: &str = "updated_at";
pub(super) const ORDER_ID_COLUMN: &str = "order_id";
pub(super) const ORDER_VERSION_COLUMN: &str = "order_version";
pub(super) const KIND_COLUMN: &str = "kind";
pub(super) const PAYMENT_ID_COLUMN: &str = "payment_id";
pub(super) const AMOUNT_COLUMN: &str = "amount";
