use super::{created_order, pending_payment};
use crate::orders::domain::{BillingOperation, BillingStatus, OrderEventType, OrderStatus};
use crate::test_constants::{
    CANCEL_ERROR, CANCELLED_EVENT, COMPLETE_ERROR, DECLINE_PAYMENT_ERROR, DECLINE_REFUND_ERROR, PAY_ERROR, PAYMENT_DECLINED_EVENT, REFUND_DECLINED_EVENT,
    REFUND_ERROR, REQUEST_REFUND_ERROR, RETRY_PAYMENT_ERROR,
};

#[test]
fn unpaid_order_is_cancelled_immediately() {
    let mut order = created_order();

    let cancellation_event = order.cancel().expect(CANCEL_ERROR);

    assert_eq!(cancellation_event, OrderEventType::Cancelled);
    assert_eq!(order.status(), OrderStatus::Cancelled);
}

#[test]
fn paid_order_is_cancelled_only_after_successful_refund() {
    let mut order = pending_payment();

    let payment_operation = BillingOperation::payment(&order);

    order.settle_billing(&payment_operation, BillingStatus::Succeeded).expect(PAY_ERROR);

    let cancellation_event = order.cancel().expect(CANCEL_ERROR);

    assert_eq!(cancellation_event, OrderEventType::RefundRequested);
    assert_eq!(order.status(), OrderStatus::RefundPending);

    let refund_operation = BillingOperation::refund(&order, payment_operation.id());

    let refund_settlement_event = order.settle_billing(&refund_operation, BillingStatus::Succeeded).expect(REFUND_ERROR);

    assert_eq!(order.status(), OrderStatus::Cancelled);
    assert_eq!(order.version().revision(), 6);
    assert_eq!(refund_settlement_event.as_str(), CANCELLED_EVENT);
}

#[test]
fn declined_operations_restore_the_previous_stable_status() {
    let mut order = pending_payment();

    let payment_operation = BillingOperation::payment(&order);

    let payment_declined_event = order.settle_billing(&payment_operation, BillingStatus::Declined).expect(DECLINE_PAYMENT_ERROR);

    assert_eq!(order.status(), OrderStatus::Confirmed);
    assert_eq!(payment_declined_event.as_str(), PAYMENT_DECLINED_EVENT);

    order.request_payment().expect(RETRY_PAYMENT_ERROR);

    let payment_operation = BillingOperation::payment(&order);

    order.settle_billing(&payment_operation, BillingStatus::Succeeded).expect(PAY_ERROR);

    order.cancel().expect(REQUEST_REFUND_ERROR);

    let refund_operation = BillingOperation::refund(&order, payment_operation.id());

    let paid_at = order.snapshot().milestones.paid_at;
    assert!(paid_at.is_some());

    let refund_declined_event = order.settle_billing(&refund_operation, BillingStatus::Declined).expect(DECLINE_REFUND_ERROR);

    assert_eq!(order.status(), OrderStatus::Paid);
    assert_eq!(order.snapshot().milestones.paid_at, paid_at);
    assert!(order.snapshot().milestones.refunded_at.is_none());
    assert_eq!(refund_declined_event.as_str(), REFUND_DECLINED_EVENT);

    order.complete().expect(COMPLETE_ERROR);

    assert_eq!(order.status(), OrderStatus::Completed);
    assert!(order.cancel().is_err());
}
