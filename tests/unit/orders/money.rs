use super::{cents, dollars};
use crate::orders::api::http::dto::requests::SearchOrders;
use crate::orders::usecase::SearchOrdersQuery;

#[test]
fn dollar_strings_round_trip_without_floating_point() {
    for (stored, public) in [(0, "0.00"), (1, "0.01"), (159900, "1599.00"), (i64::MAX, "92233720368547758.07")] {
        assert_eq!(dollars(stored.try_into().unwrap()), public);
        assert_eq!(cents(public).unwrap().cents(), stored);
    }
}

#[test]
fn invalid_or_overflowing_amounts_are_rejected() {
    for amount in ["", "-1", "+1", ".25", "2.", "1.234", "1e2", "0.0a", "1.1.1", "92233720368547758.08"] {
        assert!(cents(amount).is_err());
    }
}

#[test]
fn search_converts_all_price_bounds_to_cents() {
    let request: SearchOrders = serde_json::from_value(serde_json::json!({
        "min_total": "5", "max_total": "1599.00", "min_unit_price": "0.1", "max_unit_price": "6.03"
    }))
    .unwrap();

    let filters = SearchOrdersQuery::try_from(request).unwrap();

    assert_eq!(
        (filters.min_total.map(super::Money::cents), filters.max_total.map(super::Money::cents)),
        (Some(500), Some(159900))
    );
    assert_eq!(
        (filters.min_unit_price.map(super::Money::cents), filters.max_unit_price.map(super::Money::cents)),
        (Some(10), Some(603))
    );
}

#[test]
fn search_rejects_zero_units_but_accepts_a_zero_price() {
    let invalid_quantity: SearchOrders = serde_json::from_str(r#"{"min_quantity":0}"#).unwrap();
    let free_items: SearchOrders = serde_json::from_str(r#"{"max_unit_price":"0.00"}"#).unwrap();

    let rejected = SearchOrdersQuery::try_from(invalid_quantity);
    let accepted = SearchOrdersQuery::try_from(free_items).unwrap();

    assert!(matches!(rejected, Err(super::OrdersError::Invalid(_))));
    assert_eq!(accepted.max_unit_price, Some(super::Money::ZERO));
}
