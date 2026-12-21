use super::created_order;
use crate::orders::domain::{BillingOperation, BillingStatus, Milestones, Order, OrderError, OrderStatus};
use crate::test_constants::{
    CANCEL_ERROR, COMPLETE_ERROR, CONFIRM_ORDER_ERROR, CONFIRMED_STATUS, CREATE_ANOTHER_ORDER_ERROR, ID_FIELD, ITEMS_FIELD, PAY_ERROR, PRICE_FIELD,
    RESTORE_ORDER_ERROR, SERIALIZE_ORDER_ERROR, SNAPSHOT_ERROR, STATUS_FIELD,
};

#[test]
fn confirmation_increments_version_once() {
    let mut order = created_order();

    order.confirm().expect(CONFIRM_ORDER_ERROR);

    assert_eq!(order.status(), OrderStatus::Confirmed);
    assert_eq!(order.version().revision(), 2);
    assert_eq!(order.total().cents(), 319_800);
}

#[test]
fn invalid_transition_preserves_order_state() {
    let mut order = created_order();
    let original_order_json = serde_json::to_value(&order).expect(SNAPSHOT_ERROR);

    let completion_result = order.complete();

    assert_eq!(completion_result, Err(OrderError::InvalidTransition));
    assert_eq!(serde_json::to_value(&order).expect(SNAPSHOT_ERROR), original_order_json);
}

#[test]
fn overflow_preserves_the_previous_revision() {
    let mut order_snapshot = created_order().into_snapshot();
    order_snapshot.version = i64::MAX.try_into().unwrap();
    let mut order = Order::try_from(order_snapshot).expect(RESTORE_ORDER_ERROR);
    let original_updated_at = order.updated_at();

    let confirmation_result = order.confirm();

    assert_eq!(confirmation_result, Err(OrderError::VersionOverflow));
    assert_eq!(order.status(), OrderStatus::Created);
    assert_eq!(order.updated_at(), original_updated_at);
    assert_eq!(order.version().revision(), i64::MAX);
}

#[test]
fn stored_snapshot_restores_prices_and_revision_without_recreating_order() {
    let mut order = created_order();

    order.confirm().expect(CONFIRM_ORDER_ERROR);
    let order_snapshot_json = serde_json::to_value(&order).expect(SERIALIZE_ORDER_ERROR);

    let restored_order: Order = serde_json::from_value(order_snapshot_json.clone()).expect(RESTORE_ORDER_ERROR);

    assert_eq!(order_snapshot_json[ID_FIELD], order.id().to_string());
    assert_eq!(order_snapshot_json[ITEMS_FIELD][0][PRICE_FIELD], 159_900);
    assert_eq!(order_snapshot_json[STATUS_FIELD], CONFIRMED_STATUS);
    assert_eq!(serde_json::to_value(restored_order).expect(SERIALIZE_ORDER_ERROR), order_snapshot_json);
}

#[test]
fn restored_order_requires_the_milestones_of_its_status() {
    use OrderStatus::{Cancelled, Completed, Confirmed, Created, Paid, PaymentPending, RefundPending};

    let order = created_order();
    let timestamp = order.created_at();

    for (status, required_milestones) in [
        (Created, &[][..]),
        (Confirmed, &["confirmed_at"][..]),
        (PaymentPending, &["confirmed_at"][..]),
        (Paid, &["confirmed_at", "paid_at"][..]),
        (RefundPending, &["confirmed_at", "paid_at"][..]),
        (Completed, &["confirmed_at", "paid_at", "completed_at"][..]),
        (Cancelled, &["cancelled_at"][..]),
        (Cancelled, &["confirmed_at", "cancelled_at"][..]),
        (Cancelled, &["confirmed_at", "paid_at", "refunded_at", "cancelled_at"][..]),
    ] {
        let mut snapshot = serde_json::to_value(&order).unwrap();
        snapshot["status"] = serde_json::json!(status);
        for field in required_milestones {
            snapshot[*field] = serde_json::json!(timestamp);
        }

        let restored = serde_json::from_value::<Order>(snapshot.clone()).unwrap();

        assert_eq!(restored.status(), status);

        for field in ["confirmed_at", "paid_at", "completed_at", "cancelled_at", "refunded_at"] {
            // Before payment, either a created or a confirmed order can be cancelled.
            if status == Cancelled && field == "confirmed_at" && snapshot["paid_at"].is_null() {
                continue;
            }

            let mut inconsistent = snapshot.clone();
            inconsistent[field] = if snapshot[field].is_null() {
                serde_json::json!(timestamp)
            } else {
                serde_json::Value::Null
            };

            let restored_order = serde_json::from_value::<Order>(inconsistent);

            assert!(restored_order.is_err(), "{status:?} accepted a change to {field}");
        }
    }
}

#[test]
fn refunded_order_requires_a_single_refund_and_cancellation_time() {
    let mut snapshot = created_order().into_snapshot();
    let timestamp = snapshot.created_at;
    snapshot.status = OrderStatus::Cancelled;
    snapshot.milestones = Milestones {
        confirmed_at: Some(timestamp),
        paid_at: Some(timestamp),
        refunded_at: Some(timestamp),
        cancelled_at: Some(timestamp + chrono::Duration::seconds(1)),
        completed_at: None,
    };

    let restored_order = Order::try_from(snapshot);

    assert!(matches!(restored_order, Err(OrderError::InvalidSnapshot)));
}

#[test]
fn repeated_confirmation_preserves_the_confirmed_revision() {
    let mut order = created_order();

    order.confirm().expect(CONFIRM_ORDER_ERROR);
    let original_updated_at = order.updated_at();

    let confirmation_result = order.confirm();

    assert_eq!(confirmation_result, Err(OrderError::InvalidTransition));
    assert_eq!(order.status(), OrderStatus::Confirmed);
    assert_eq!(order.version().revision(), 2);
    assert_eq!(order.updated_at(), original_updated_at);
}

#[test]
fn identical_purchases_receive_distinct_service_generated_uuids() {
    let order = created_order();

    let second_order = Order::create(order.customer_id(), order.items().to_vec(), super::terms()).expect(CREATE_ANOTHER_ORDER_ERROR);

    assert_ne!(order.id(), second_order.id());
    assert_eq!(order.id().as_uuid().get_version_num(), 7);
    assert_eq!(second_order.id().as_uuid().get_version_num(), 7);
}

#[test]
fn repeated_payment_and_completion_do_not_advance_the_order() {
    let mut order = super::pending_payment();

    let repeated_payment_result = order.request_payment();

    assert_eq!(repeated_payment_result, Err(OrderError::InvalidTransition));
    assert_eq!(order.version().revision(), 3);

    let payment_operation = BillingOperation::payment(&order);

    order.settle_billing(&payment_operation, BillingStatus::Succeeded).expect(PAY_ERROR);

    order.complete().expect(COMPLETE_ERROR);

    let repeated_completion_result = order.complete();

    assert_eq!(repeated_completion_result, Err(OrderError::InvalidTransition));
    assert_eq!(order.version().revision(), 5);
}

#[test]
fn repeated_cancellation_does_not_change_the_order() {
    let mut order = created_order();

    order.cancel().expect(CANCEL_ERROR);

    let cancellation_result = order.cancel();

    assert_eq!(cancellation_result, Err(OrderError::InvalidTransition));
    assert_eq!(order.status(), OrderStatus::Cancelled);
    assert_eq!(order.version().revision(), 2);
}
