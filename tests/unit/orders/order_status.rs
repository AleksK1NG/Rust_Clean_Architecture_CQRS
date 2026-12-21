use crate::orders::domain::{BillingKind, BillingStatus, OrderError, OrderEventType, OrderStatus};

#[test]
fn only_defined_transitions_are_accepted() {
    use OrderStatus::{Cancelled, Completed, Confirmed, Created, Paid, PaymentPending, RefundPending};

    for order_status in [Created, Confirmed, PaymentPending, Paid, RefundPending, Completed, Cancelled] {
        assert_eq!(order_status.confirm().ok(), (order_status == Created).then_some(Confirmed));
        assert_eq!(order_status.request_payment().ok(), (order_status == Confirmed).then_some(PaymentPending));
        assert_eq!(order_status.complete().ok(), (order_status == Paid).then_some(Completed));

        let expected_event = match order_status {
            Created | Confirmed => Ok(OrderEventType::Cancelled),
            Paid => Ok(OrderEventType::RefundRequested),
            _ => Err(OrderError::InvalidTransition),
        };

        assert_eq!(order_status.cancel(), expected_event);
    }
}

#[test]
fn only_matching_final_results_can_settle_an_operation() {
    use BillingKind::{Payment, Refund};
    use BillingStatus::{Declined, Pending, Succeeded};
    use OrderStatus::{Cancelled, Completed, Confirmed, Created, Paid, PaymentPending, RefundPending};

    for order_status in [Created, Confirmed, PaymentPending, Paid, RefundPending, Completed, Cancelled] {
        for billing_kind in [Payment, Refund] {
            for billing_status in [Pending, Succeeded, Declined] {
                let expected_event = match (order_status, billing_kind, billing_status) {
                    (PaymentPending, Payment, Succeeded) => Some(OrderEventType::Paid),
                    (PaymentPending, Payment, Declined) => Some(OrderEventType::PaymentDeclined),
                    (RefundPending, Refund, Succeeded) => Some(OrderEventType::Cancelled),
                    (RefundPending, Refund, Declined) => Some(OrderEventType::RefundDeclined),
                    _ => None,
                };

                assert_eq!(
                    order_status.settle(billing_kind, billing_status).ok(),
                    expected_event,
                    "{order_status:?} {billing_kind:?} {billing_status:?}"
                );
            }
        }
    }
}
