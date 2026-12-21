use super::pending_payment;
use crate::orders::domain::{BillingKind, BillingOperation, BillingStatus, OrderError, OrderStatus};
use crate::test_constants::{
    DECLINE_ERROR, ID_FIELD, KIND_FIELD, ORDER_ID_FIELD, OTHER_CURRENCY, PAY_ERROR, PAYMENT_ID_FIELD, PAYMENT_KIND, PENDING_STATUS, REFUND_ERROR, REFUND_KIND,
    REQUEST_REFUND_ERROR, RESTORE_BILLING_ERROR, RETRY_BILLING_ERROR, SERIALIZE_BILLING_ERROR, SETTLE_RETRY_ERROR, STATUS_FIELD,
};

#[test]
fn refund_references_the_original_payment() {
    let mut order = pending_payment();

    let payment_operation = BillingOperation::payment(&order);

    order.settle_billing(&payment_operation, BillingStatus::Succeeded).expect(PAY_ERROR);

    order.cancel().expect(REQUEST_REFUND_ERROR);

    let refund_operation = BillingOperation::refund(&order, payment_operation.id());

    assert_eq!(payment_operation.payment_id(), None);
    assert_eq!(refund_operation.payment_id(), Some(payment_operation.id()));
    assert_eq!(refund_operation.amount(), payment_operation.amount());
    assert_eq!(refund_operation.kind(), BillingKind::Refund);
    assert_eq!(refund_operation.status(), BillingStatus::Pending);
}

#[test]
fn persisted_payment_keeps_the_wire_format_and_rejects_a_missing_refund_reference() {
    let order = pending_payment();

    let payment_operation = BillingOperation::payment(&order);

    let mut payment_json = serde_json::to_value(&payment_operation).expect(SERIALIZE_BILLING_ERROR);

    assert_eq!(payment_json[ID_FIELD], payment_operation.id().to_string());
    assert_eq!(payment_json[ORDER_ID_FIELD], order.id().to_string());
    assert_eq!(payment_json[KIND_FIELD], PAYMENT_KIND);
    assert_eq!(payment_json[STATUS_FIELD], PENDING_STATUS);
    assert!(payment_json[PAYMENT_ID_FIELD].is_null());

    payment_json[KIND_FIELD] = serde_json::json!(REFUND_KIND);

    assert!(serde_json::from_value::<BillingOperation>(payment_json).is_err());
}

#[test]
fn previous_attempt_cannot_settle_a_new_payment() {
    let mut order = pending_payment();
    let first_payment_operation = BillingOperation::payment(&order);

    order.settle_billing(&first_payment_operation, BillingStatus::Declined).expect(DECLINE_ERROR);

    order.request_payment().expect(RETRY_BILLING_ERROR);
    let retry_payment_operation = BillingOperation::payment(&order);

    let settlement_result = order.settle_billing(&first_payment_operation, BillingStatus::Succeeded);

    assert_eq!(settlement_result, Err(OrderError::StaleBillingOperation));
    assert_eq!(order.status(), OrderStatus::PaymentPending);
    assert_eq!(order.version().revision(), 5);

    order.settle_billing(&retry_payment_operation, BillingStatus::Succeeded).expect(SETTLE_RETRY_ERROR);

    assert_eq!(order.status(), OrderStatus::Paid);
    assert_eq!(order.version().revision(), 6);
}

#[test]
fn operation_for_another_order_is_rejected_even_at_the_same_revision() {
    let mut order = pending_payment();
    let other_order_payment = BillingOperation::payment(&pending_payment());

    let settlement_result = order.settle_billing(&other_order_payment, BillingStatus::Succeeded);

    assert_eq!(settlement_result, Err(OrderError::StaleBillingOperation));
    assert_eq!(order.status(), OrderStatus::PaymentPending);
    assert_eq!(order.version().revision(), 3);
}

#[test]
fn late_payment_cannot_reopen_a_refunded_order() {
    let mut order = pending_payment();

    let payment_operation = BillingOperation::payment(&order);

    order.settle_billing(&payment_operation, BillingStatus::Succeeded).expect(PAY_ERROR);

    order.cancel().expect(REQUEST_REFUND_ERROR);

    let refund_operation = BillingOperation::refund(&order, payment_operation.id());

    order.settle_billing(&refund_operation, BillingStatus::Succeeded).expect(REFUND_ERROR);

    let settlement_result = order.settle_billing(&payment_operation, BillingStatus::Succeeded);

    assert_eq!(settlement_result, Err(OrderError::StaleBillingOperation));
    assert_eq!(order.status(), OrderStatus::Cancelled);
    assert_eq!(order.version().revision(), 6);
}

#[test]
fn mismatched_billing_amount_or_currency_cannot_settle_order() {
    let mut order = pending_payment();
    let mut wrong_amount = BillingOperation::payment(&order).into_snapshot();
    wrong_amount.amount = (wrong_amount.amount.cents() + 1).try_into().unwrap();

    let mut wrong_currency = BillingOperation::payment(&order).into_snapshot();
    wrong_currency.currency = OTHER_CURRENCY.to_owned().try_into().unwrap();

    for snapshot in [wrong_amount, wrong_currency] {
        let operation = BillingOperation::try_from(snapshot).expect(RESTORE_BILLING_ERROR);

        let settlement = order.settle_billing(&operation, BillingStatus::Succeeded);

        assert_eq!(settlement, Err(OrderError::InvalidSnapshot));
        assert_eq!(order.status(), OrderStatus::PaymentPending);
        assert_eq!(order.version().revision(), 3);
    }
}
