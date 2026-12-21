-- Stop older writers before upgrading. Their operations do not record a revision.
ALTER TABLE billing_operations ADD COLUMN order_version bigint;

UPDATE billing_operations AS operation
SET order_version = orders.version
FROM orders
WHERE operation.order_id = orders.id
  AND operation.status = 'pending'
  AND ((operation.kind = 'payment' AND orders.status = 'payment_pending')
    OR (operation.kind = 'refund' AND orders.status = 'refund_pending'));

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM billing_operations WHERE status = 'pending' AND order_version IS NULL) THEN
        RAISE EXCEPTION 'Cannot match pending billing operations to their order revisions';
    END IF;
END $$;

DROP INDEX billing_one_pending_per_order_idx;
DROP INDEX billing_one_success_per_kind_idx;

CREATE INDEX billing_operations_order_id_idx ON billing_operations (order_id);
