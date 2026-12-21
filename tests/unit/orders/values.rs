use super::{created_order, pending_payment};
use crate::orders::domain::{BillingOperation, CountryCode, Currency, Email, Money, Order, OrderError, OrderNumber, OrderVersion, Quantity, Sku, TaxRate};

#[test]
fn constructors_reject_invalid_business_values() {
    assert!(Quantity::try_from(0).is_err());
    assert!(Money::try_from(-1).is_err());
    assert!(TaxRate::try_from(10_001).is_err());
    assert!(OrderVersion::try_from(0).is_err());
    assert!(Sku::try_from("  ".to_owned()).is_err());
    assert!(Currency::try_from("usd".to_owned()).is_err());
    assert!(CountryCode::try_from("USA".to_owned()).is_err());
    assert!(Email::try_from("user@".to_owned()).is_err());
    assert!(OrderNumber::try_from("ORD-123".to_owned()).is_err());
}

#[test]
fn money_checks_limits_and_rounds_tax_once_per_line() {
    let maximum = Money::try_from(i64::MAX).unwrap();
    let cent = Money::try_from(1).unwrap();
    let full_rate = TaxRate::try_from(10_000).unwrap();

    let tax = maximum.tax(full_rate).unwrap();

    assert_eq!(tax, maximum);
    assert_eq!(maximum.checked_add(cent), Err(OrderError::TotalOverflow));
    assert!(Money::ZERO.checked_sub(cent).is_err());
}

#[test]
fn invalid_scalars_cannot_enter_through_deserialization() {
    assert!(serde_json::from_str::<Money>("-1").is_err());
    assert!(serde_json::from_str::<Quantity>("0").is_err());
    assert!(serde_json::from_str::<OrderVersion>("0").is_err());
    assert!(serde_json::from_str::<TaxRate>("10001").is_err());
    assert!(serde_json::from_str::<Email>(r#""invalid""#).is_err());
    assert!(serde_json::from_str::<CountryCode>(r#""us""#).is_err());
    assert!(serde_json::from_str::<Currency>(r#""US""#).is_err());
    assert!(serde_json::from_str::<OrderNumber>(r#""ORD-""#).is_err());
    assert!(serde_json::from_str::<Sku>(r#"" ""#).is_err());
}

#[test]
fn snapshot_uses_scalar_fields_and_checks_the_order_number_against_its_id() {
    let order = created_order();
    let other_order = created_order();
    let mut snapshot = serde_json::to_value(&order).unwrap();

    assert_eq!(snapshot["items"][0]["id"], order.items()[0].id.to_string());
    assert_eq!(snapshot["items"][0]["quantity"], 2);
    assert_eq!(snapshot["currency"], "USD");
    assert_eq!(snapshot["version"], 1);

    snapshot["order_number"] = serde_json::to_value(OrderNumber::for_order(other_order.id())).unwrap();

    assert!(serde_json::from_value::<Order>(snapshot).is_err());
}

#[test]
fn a_legacy_operation_without_a_revision_cannot_settle_a_pending_order() {
    let order = pending_payment();
    let payment = BillingOperation::payment(&order);
    let snapshot = serde_json::to_value(payment).unwrap();

    let restored: BillingOperation = serde_json::from_value(snapshot).unwrap();

    assert_eq!(restored.order_version(), None);
    assert_eq!(order.validate_billing_operation(&restored), Err(OrderError::StaleBillingOperation));
}
