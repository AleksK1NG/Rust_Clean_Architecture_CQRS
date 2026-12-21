use super::{CountryCode, Email, Money, OrderNumber, Quantity, TaxRate};
use super::{OrderError, OrderId, OrderItem, OrderStatus};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SalesChannel {
    Web,
    Mobile,
    Store,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FulfillmentMethod {
    Pickup,
    Courier,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recipient {
    pub first_name: String,
    pub last_name: String,
    pub email: Email,
    pub phone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryAddress {
    pub country_code: CountryCode,
    pub state: String,
    pub city: String,
    pub postal_code: String,
    pub address_line_1: String,
    pub address_line_2: Option<String>,
    pub delivery_instructions: Option<String>,
}

/// Private checkout data never belongs to the event snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct DeliveryDetails {
    pub recipient: Recipient,
    pub delivery_address: Option<DeliveryAddress>,
}

impl DeliveryDetails {
    pub fn valid_for(&self, method: FulfillmentMethod) -> bool {
        let recipient = &self.recipient;
        if [&recipient.first_name, &recipient.last_name, &recipient.phone].iter().any(|field| field.trim().is_empty()) {
            return false;
        }

        match (method, &self.delivery_address) {
            (FulfillmentMethod::Pickup, None) => true,
            (FulfillmentMethod::Courier, Some(address)) => [&address.city, &address.state, &address.postal_code, &address.address_line_1]
                .iter()
                .all(|field| !field.trim().is_empty()),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CheckoutTerms {
    pub sales_channel: SalesChannel,
    pub fulfillment_method: FulfillmentMethod,
    pub tax_rate_bps: TaxRate,
    pub shipping: Money,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checkout {
    pub order_number: OrderNumber,
    pub sales_channel: SalesChannel,
    pub fulfillment_method: FulfillmentMethod,
    pub tax_rate_bps: TaxRate,
    pub shipping: Money,
    pub items_count: u32,
    pub total_quantity: Quantity,
    pub subtotal: Money,
    pub discount: Money,
    pub tax: Money,
}

impl Checkout {
    pub fn calculate(id: OrderId, items: &[OrderItem], terms: CheckoutTerms) -> Result<Self, OrderError> {
        if items.is_empty() || (terms.fulfillment_method == FulfillmentMethod::Pickup && terms.shipping != Money::ZERO) {
            return Err(OrderError::InvalidSnapshot);
        }

        let mut total_units = 0_u32;
        let mut subtotal = Money::ZERO;
        let mut discount = Money::ZERO;
        let mut tax = Money::ZERO;
        let mut products = std::collections::HashSet::new();

        for item in items {
            item.validate(terms.tax_rate_bps)?;

            if !products.insert(item.product_id) {
                return Err(OrderError::InvalidSnapshot);
            }

            total_units = total_units.checked_add(item.quantity.units()).ok_or(OrderError::TotalOverflow)?;
            subtotal = subtotal.checked_add(item.subtotal)?;
            discount = discount.checked_add(item.discount)?;
            tax = tax.checked_add(item.tax)?;
        }

        Ok(Self {
            order_number: OrderNumber::for_order(id),
            sales_channel: terms.sales_channel,
            fulfillment_method: terms.fulfillment_method,
            tax_rate_bps: terms.tax_rate_bps,
            shipping: terms.shipping,
            items_count: u32::try_from(items.len()).map_err(|_| OrderError::TotalOverflow)?,
            total_quantity: total_units.try_into()?,
            subtotal,
            discount,
            tax,
        })
    }

    pub fn total(&self) -> Result<Money, OrderError> {
        self.subtotal.checked_sub(self.discount)?.checked_add(self.tax)?.checked_add(self.shipping)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Milestones {
    pub confirmed_at: Option<DateTime<Utc>>,
    pub paid_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub refunded_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

impl Milestones {
    /// Validate the history that led to the current status, including both paths to cancellation.
    pub(super) fn valid_for(&self, status: OrderStatus) -> bool {
        let completed = status == OrderStatus::Completed;
        let cancelled = status == OrderStatus::Cancelled;
        if self.completed_at.is_some() != completed || self.cancelled_at.is_some() != cancelled {
            return false;
        }

        // A successful refund cancels the order in the same transition.
        if self.refunded_at.is_some() && self.refunded_at != self.cancelled_at {
            return false;
        }

        // An unpaid order can be cancelled before or after confirmation.
        match status {
            OrderStatus::Created => self.confirmed_at.is_none() && self.paid_at.is_none(),
            OrderStatus::Confirmed | OrderStatus::PaymentPending => self.confirmed_at.is_some() && self.paid_at.is_none(),
            OrderStatus::Paid | OrderStatus::RefundPending | OrderStatus::Completed => self.confirmed_at.is_some() && self.paid_at.is_some(),
            OrderStatus::Cancelled if self.paid_at.is_some() => self.confirmed_at.is_some() && self.refunded_at.is_some(),
            OrderStatus::Cancelled => self.refunded_at.is_none(),
        }
    }
}
