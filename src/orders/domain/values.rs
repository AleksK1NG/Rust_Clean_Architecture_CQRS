use super::{OrderError, OrderId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "i64")]
pub struct Money(i64);

impl TryFrom<i64> for Money {
    type Error = OrderError;

    fn try_from(cents: i64) -> Result<Self, Self::Error> {
        if cents >= 0 {
            return Ok(Self(cents));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl Money {
    pub fn cents(self) -> i64 {
        self.0
    }

    pub const ZERO: Self = Self(0);

    pub fn checked_add(self, other: Self) -> Result<Self, OrderError> {
        self.0.checked_add(other.0).map(Self).ok_or(OrderError::TotalOverflow)
    }

    pub fn checked_sub(self, discount: Self) -> Result<Self, OrderError> {
        Self::try_from(self.0 - discount.0)
    }

    pub fn for_quantity(self, quantity: Quantity) -> Result<Self, OrderError> {
        self.0.checked_mul(i64::from(quantity.units())).map(Self).ok_or(OrderError::TotalOverflow)
    }

    pub fn tax(self, rate: TaxRate) -> Result<Self, OrderError> {
        // Round half up once per line, before adding shipping.
        let rounded = (i128::from(self.0) * i128::from(rate.basis_points()) + 5000) / 10000;

        i64::try_from(rounded).map(Self).map_err(|_| OrderError::TotalOverflow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct Quantity(u32);

impl TryFrom<u32> for Quantity {
    type Error = OrderError;

    fn try_from(units: u32) -> Result<Self, Self::Error> {
        if units > 0 {
            return Ok(Self(units));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl Quantity {
    pub fn units(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "i64")]
pub struct OrderVersion(i64);

impl TryFrom<i64> for OrderVersion {
    type Error = OrderError;

    fn try_from(revision: i64) -> Result<Self, Self::Error> {
        if revision > 0 {
            return Ok(Self(revision));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl OrderVersion {
    pub fn revision(self) -> i64 {
        self.0
    }

    pub const INITIAL: Self = Self(1);

    pub fn next(self) -> Result<Self, OrderError> {
        self.0.checked_add(1).map(Self).ok_or(OrderError::VersionOverflow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u16")]
pub struct TaxRate(u16);

impl TryFrom<u16> for TaxRate {
    type Error = OrderError;

    fn try_from(basis_points: u16) -> Result<Self, Self::Error> {
        if basis_points <= 10_000 {
            return Ok(Self(basis_points));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl TaxRate {
    pub fn basis_points(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Sku(String);

impl TryFrom<String> for Sku {
    type Error = OrderError;

    fn try_from(sku: String) -> Result<Self, Self::Error> {
        if !sku.trim().is_empty() {
            return Ok(Self(sku));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl Sku {
    pub fn into_string(self) -> String {
        self.0
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Currency(String);

impl TryFrom<String> for Currency {
    type Error = OrderError;

    fn try_from(code: String) -> Result<Self, Self::Error> {
        if code.len() == 3 && code.bytes().all(|letter| letter.is_ascii_uppercase()) {
            return Ok(Self(code));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl Currency {
    pub fn into_string(self) -> String {
        self.0
    }

    pub fn usd() -> Self {
        Self(super::ORDER_CURRENCY.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct CountryCode(String);

impl TryFrom<String> for CountryCode {
    type Error = OrderError;

    fn try_from(code: String) -> Result<Self, Self::Error> {
        if code.len() == 2 && code.bytes().all(|letter| letter.is_ascii_uppercase()) {
            return Ok(Self(code));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl CountryCode {
    pub fn into_string(self) -> String {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Email(String);

impl TryFrom<String> for Email {
    type Error = OrderError;

    fn try_from(email: String) -> Result<Self, Self::Error> {
        if email.split_once('@').is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty()) {
            return Ok(Self(email));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl Email {
    pub fn into_string(self) -> String {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct OrderNumber(String);

impl TryFrom<String> for OrderNumber {
    type Error = OrderError;

    fn try_from(number: String) -> Result<Self, Self::Error> {
        if number
            .strip_prefix("ORD-")
            .is_some_and(|suffix| suffix.len() == 32 && suffix.bytes().all(|digit| digit.is_ascii_digit() || matches!(digit, b'A'..=b'F')))
        {
            return Ok(Self(number));
        }

        Err(OrderError::InvalidSnapshot)
    }
}

impl OrderNumber {
    pub fn into_string(self) -> String {
        self.0
    }

    pub fn for_order(id: OrderId) -> Self {
        Self(format!("ORD-{}", id.as_uuid().simple().to_string().to_uppercase()))
    }
}
