//! Only the public Orders API uses USD strings. Internal contracts use integer cents.
use crate::orders::domain::Money;
use crate::orders::usecase::OrdersError;

pub(super) fn dollars(amount: Money) -> String {
    let cents = amount.cents();

    format!("{}.{:02}", cents / 100, cents % 100)
}

pub(super) fn cents(amount: &str) -> Result<Money, OrdersError> {
    const INVALID: &str = "expected a nonnegative USD amount with up to two decimal places";

    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, "00"));
    if whole.is_empty() || !whole.bytes().all(|digit| digit.is_ascii_digit()) {
        return Err(OrdersError::Invalid(INVALID));
    }

    let fractional_cents = match fraction.as_bytes() {
        [tenths @ b'0'..=b'9'] => (tenths - b'0') * 10,
        [tenths @ b'0'..=b'9', hundredths @ b'0'..=b'9'] => (tenths - b'0') * 10 + (hundredths - b'0'),
        _ => return Err(OrdersError::Invalid(INVALID)),
    };

    let cents = whole
        .parse::<i64>()
        .ok()
        .and_then(|dollars| dollars.checked_mul(100))
        .and_then(|cents| cents.checked_add(i64::from(fractional_cents)))
        .ok_or(OrdersError::Invalid(INVALID))?;

    Money::try_from(cents).map_err(|_| OrdersError::Invalid(INVALID))
}

#[cfg(test)]
#[path = "../../../../tests/unit/orders/money.rs"]
mod tests;
