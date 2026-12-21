CREATE TABLE orders (
    id uuid PRIMARY KEY,
    customer_id uuid NOT NULL,
    status text NOT NULL,
    version bigint NOT NULL CHECK (version > 0),
    checkout jsonb NOT NULL,
    milestones jsonb NOT NULL,
    items jsonb NOT NULL CHECK (jsonb_array_length(items) > 0),
    total bigint NOT NULL CHECK (total >= 0),
    currency text NOT NULL CHECK (currency = 'USD'),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX orders_customer_id_id_idx ON orders (customer_id, id DESC);

CREATE TABLE order_delivery_details (
    order_id uuid PRIMARY KEY REFERENCES orders(id) ON DELETE CASCADE,
    details jsonb NOT NULL
);

CREATE TABLE billing_operations (
    id uuid PRIMARY KEY,
    order_id uuid NOT NULL REFERENCES orders (id),
    kind text NOT NULL CHECK (kind IN ('payment', 'refund')),
    status text NOT NULL,
    payment_id uuid REFERENCES billing_operations (id),
    amount bigint NOT NULL CHECK (amount >= 0),
    currency text NOT NULL CHECK (currency = 'USD'),
    next_check_at timestamptz NOT NULL DEFAULT now(),
    locked_until timestamptz,
    lock_id uuid,
    CHECK ((kind = 'payment' AND payment_id IS NULL) OR (kind = 'refund' AND payment_id IS NOT NULL)),
    CHECK ((lock_id IS NULL) = (locked_until IS NULL))
);

CREATE INDEX billing_operations_pending_idx ON billing_operations (next_check_at, id) WHERE status = 'pending';
CREATE UNIQUE INDEX billing_one_pending_per_order_idx ON billing_operations (order_id) WHERE status = 'pending';
CREATE UNIQUE INDEX billing_one_success_per_kind_idx ON billing_operations (order_id, kind) WHERE status = 'succeeded';
