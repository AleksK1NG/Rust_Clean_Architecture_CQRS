//! HTTP response types keep their published schema names independent of the domain.

use crate::orders::api::http::constants::ORDERS_PATH;
use crate::orders::api::http::money;
use crate::orders::constants::INVALID_RECIPIENT_OR_ADDRESS;
use crate::orders::domain;
use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Current state of the order.
///
/// - `created`: The order is awaiting confirmation.
/// - `confirmed`: The order can be paid.
/// - `payment_pending`: Payment is being processed.
/// - `paid`: Payment succeeded.
/// - `refund_pending`: A full refund is being processed.
/// - `cancelled`: The order was cancelled before payment or after a successful refund.
/// - `completed`: The paid order was marked complete.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(in crate::orders::api::http) enum OrderStatus {
    Created,
    Confirmed,
    PaymentPending,
    Paid,
    RefundPending,
    Cancelled,
    Completed,
}

/// A line item with the catalog details recorded at checkout.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(in crate::orders::api::http) struct OrderItem {
    /// ID of the product in the catalog.
    pub product_id: Uuid,
    /// Line ID assigned at checkout.
    pub id: Uuid,
    /// Exact stock keeping unit.
    pub sku: String,
    /// Exact product title.
    pub title: String,
    /// Product description at checkout.
    pub description: String,
    /// Manufacturer.
    pub brand: String,
    /// Product model.
    pub model: String,
    /// Catalog category.
    pub category: String,
    /// Product gallery, primary image first.
    pub image_urls: Vec<String>,
    /// Variant specifications at checkout.
    pub attributes: std::collections::BTreeMap<String, String>,
    /// Unit price before discounts in USD, always with two decimal places.
    #[schema(example = "1699.00", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub list_price: String,
    /// Discounted unit price in USD, always with two decimal places.
    #[schema(example = "1599.00", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub unit_price: String,
    /// Units purchased.
    pub quantity: u32,
    /// Amount before discounts and tax in USD, always with two decimal places.
    #[schema(example = "3398.00", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub subtotal: String,
    /// Amount saved in USD, always with two decimal places.
    #[schema(example = "200.00", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub discount: String,
    /// Tax rounded per line in USD, always with two decimal places.
    #[schema(example = "255.84", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub tax: String,
    /// Amount including tax in USD, always with two decimal places.
    #[schema(example = "3453.84", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub total: String,
}

/// An order with its current state and the line items recorded at checkout.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(in crate::orders::api::http) struct Order {
    /// Store reference for this order.
    pub order_number: String,
    /// Channel used at checkout.
    pub sales_channel: SalesChannel,
    /// Pickup or courier delivery.
    pub fulfillment_method: FulfillmentMethod,
    /// Demo tax rate in basis points.
    pub tax_rate_bps: u16,
    /// Delivery fee in USD, always with two decimal places.
    #[schema(example = "15.00", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub shipping: String,
    /// Number of distinct products.
    pub items_count: u32,
    /// Units across all lines.
    pub total_quantity: u32,
    /// Amount before discounts and tax in USD, always with two decimal places.
    #[schema(example = "3647.00", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub subtotal: String,
    /// Amount saved in USD, always with two decimal places.
    #[schema(example = "200.00", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub discount: String,
    /// Tax rounded per line in USD, always with two decimal places.
    #[schema(example = "275.76", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub tax: String,
    /// Confirmed at.
    pub confirmed_at: Option<DateTime<Utc>>,
    /// Paid at.
    pub paid_at: Option<DateTime<Utc>>,
    /// Cancelled at.
    pub cancelled_at: Option<DateTime<Utc>>,
    /// Refunded at.
    pub refunded_at: Option<DateTime<Utc>>,
    /// Completed at.
    pub completed_at: Option<DateTime<Utc>>,

    /// ID of the order.
    pub id: Uuid,
    /// ID of the customer who placed the order.
    pub customer_id: Uuid,
    /// Current state in the order lifecycle.
    pub status: OrderStatus,
    /// Revision number that increases when the order state changes.
    pub version: i64,
    /// Three-letter currency code used for all amounts in the order.
    pub currency: String,
    /// Order total including line taxes and delivery in USD, always with two decimal places.
    #[schema(example = "3737.76", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub total: String,
    /// Line items recorded at checkout.
    pub items: Vec<OrderItem>,
    /// Order creation time in UTC, formatted as RFC 3339.
    pub created_at: DateTime<Utc>,
    /// Time of the most recent order update in UTC, formatted as RFC 3339.
    pub updated_at: DateTime<Utc>,
}

/// Billing action. `payment` charges the full order amount and `refund` returns it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(in crate::orders::api::http) enum BillingKind {
    Payment,
    Refund,
}

/// Processing status of the billing operation.
///
/// - `pending`: A final result has not been recorded.
/// - `succeeded`: The billing provider completed the operation successfully.
/// - `declined`: The billing provider declined the operation.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(in crate::orders::api::http) enum BillingStatus {
    Pending,
    Succeeded,
    Declined,
}

/// A payment or refund for the full order amount.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(in crate::orders::api::http) struct BillingOperation {
    /// ID shared by the Orders service and the billing provider for this operation.
    pub id: Uuid,
    /// ID of the order associated with the operation.
    pub order_id: Uuid,
    /// Whether this operation is a payment or a refund.
    pub kind: BillingKind,
    /// Current processing status.
    pub status: BillingStatus,
    /// ID of the original payment for a refund.
    pub payment_id: Option<Uuid>,
    /// Amount to charge or refund in USD, always with two decimal places.
    #[schema(example = "3737.76", pattern = r"^[0-9]+[.][0-9]{2}$")]
    pub amount: String,
    /// Three-letter currency code for the billing amount.
    pub currency: String,
}

/// Private recipient contact details.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::orders::api::http) struct Recipient {
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: String,
    /// Contact email address.
    pub email: String,
    /// Contact phone number.
    pub phone: String,
}

impl TryFrom<Recipient> for domain::Recipient {
    type Error = crate::orders::usecase::OrdersError;

    fn try_from(details: Recipient) -> Result<Self, Self::Error> {
        Ok(Self {
            first_name: details.first_name,
            last_name: details.last_name,
            email: details.email.try_into().map_err(|_| Self::Error::Invalid(INVALID_RECIPIENT_OR_ADDRESS))?,
            phone: details.phone,
        })
    }
}

impl From<domain::Recipient> for Recipient {
    fn from(details: domain::Recipient) -> Self {
        Self {
            first_name: details.first_name,
            last_name: details.last_name,
            email: details.email.into_string(),
            phone: details.phone,
        }
    }
}

/// Private courier destination.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::orders::api::http) struct DeliveryAddress {
    /// Two uppercase letters.
    pub country_code: String,
    /// State.
    pub state: String,
    /// City.
    pub city: String,
    /// Postal code.
    pub postal_code: String,
    /// Street and building number.
    pub address_line_1: String,
    /// Apartment or suite.
    pub address_line_2: Option<String>,
    /// Delivery instructions.
    pub delivery_instructions: Option<String>,
}

impl TryFrom<DeliveryAddress> for domain::DeliveryAddress {
    type Error = crate::orders::usecase::OrdersError;

    fn try_from(details: DeliveryAddress) -> Result<Self, Self::Error> {
        Ok(Self {
            country_code: details.country_code.try_into().map_err(|_| Self::Error::Invalid(INVALID_RECIPIENT_OR_ADDRESS))?,
            state: details.state,
            city: details.city,
            postal_code: details.postal_code,
            address_line_1: details.address_line_1,
            address_line_2: details.address_line_2,
            delivery_instructions: details.delivery_instructions,
        })
    }
}

impl From<domain::DeliveryAddress> for DeliveryAddress {
    fn from(details: domain::DeliveryAddress) -> Self {
        Self {
            country_code: details.country_code.into_string(),
            state: details.state,
            city: details.city,
            postal_code: details.postal_code,
            address_line_1: details.address_line_1,
            address_line_2: details.address_line_2,
            delivery_instructions: details.delivery_instructions,
        }
    }
}

/// Storefront used to place the order.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(in crate::orders::api::http) enum SalesChannel {
    Web,
    Mobile,
    Store,
}

impl From<SalesChannel> for domain::SalesChannel {
    fn from(choice: SalesChannel) -> Self {
        match choice {
            SalesChannel::Web => Self::Web,
            SalesChannel::Mobile => Self::Mobile,
            SalesChannel::Store => Self::Store,
        }
    }
}

impl From<domain::SalesChannel> for SalesChannel {
    fn from(choice: domain::SalesChannel) -> Self {
        match choice {
            domain::SalesChannel::Web => Self::Web,
            domain::SalesChannel::Mobile => Self::Mobile,
            domain::SalesChannel::Store => Self::Store,
        }
    }
}

/// How the customer receives the goods.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(in crate::orders::api::http) enum FulfillmentMethod {
    Pickup,
    Courier,
}

impl From<FulfillmentMethod> for domain::FulfillmentMethod {
    fn from(choice: FulfillmentMethod) -> Self {
        match choice {
            FulfillmentMethod::Pickup => Self::Pickup,
            FulfillmentMethod::Courier => Self::Courier,
        }
    }
}

impl From<domain::FulfillmentMethod> for FulfillmentMethod {
    fn from(choice: domain::FulfillmentMethod) -> Self {
        match choice {
            domain::FulfillmentMethod::Pickup => Self::Pickup,
            domain::FulfillmentMethod::Courier => Self::Courier,
        }
    }
}

/// Order and private delivery details for the local demo.
#[derive(Serialize, ToSchema)]
pub(in crate::orders::api::http) struct OrderDetails {
    #[serde(flatten)]
    /// Commercial order snapshot.
    pub order: Order,
    /// Fictional recipient, local demo only.
    pub recipient: Recipient,
    /// Required for courier and omitted for pickup.
    pub delivery_address: Option<DeliveryAddress>,
}

/// Sequential search results.
#[derive(Serialize, ToSchema)]
pub(in crate::orders::api::http) struct CursorOrders {
    /// Matching orders with all purchased items.
    pub orders: Vec<Order>,
    /// Continuation token or null on the last page.
    pub next_cursor: Option<String>,
}

/// Numbered search results.
#[derive(Serialize, ToSchema)]
pub(in crate::orders::api::http) struct PagedOrders {
    /// Matching orders with all purchased items.
    pub orders: Vec<Order>,
    /// Current page, starting at one.
    pub page: u32,
    /// Exact number of matching orders.
    pub total: u64,
}

impl From<domain::OrderStatus> for OrderStatus {
    fn from(order_status: domain::OrderStatus) -> Self {
        match order_status {
            domain::OrderStatus::Created => Self::Created,
            domain::OrderStatus::Confirmed => Self::Confirmed,
            domain::OrderStatus::PaymentPending => Self::PaymentPending,
            domain::OrderStatus::Paid => Self::Paid,
            domain::OrderStatus::RefundPending => Self::RefundPending,
            domain::OrderStatus::Cancelled => Self::Cancelled,
            domain::OrderStatus::Completed => Self::Completed,
        }
    }
}

impl From<OrderStatus> for domain::OrderStatus {
    fn from(order_status_dto: OrderStatus) -> Self {
        match order_status_dto {
            OrderStatus::Created => Self::Created,
            OrderStatus::Confirmed => Self::Confirmed,
            OrderStatus::PaymentPending => Self::PaymentPending,
            OrderStatus::Paid => Self::Paid,
            OrderStatus::RefundPending => Self::RefundPending,
            OrderStatus::Cancelled => Self::Cancelled,
            OrderStatus::Completed => Self::Completed,
        }
    }
}

impl From<domain::BillingKind> for BillingKind {
    fn from(billing_kind: domain::BillingKind) -> Self {
        match billing_kind {
            domain::BillingKind::Payment => Self::Payment,
            domain::BillingKind::Refund => Self::Refund,
        }
    }
}

impl From<domain::BillingStatus> for BillingStatus {
    fn from(billing_status: domain::BillingStatus) -> Self {
        match billing_status {
            domain::BillingStatus::Pending => Self::Pending,
            domain::BillingStatus::Succeeded => Self::Succeeded,
            domain::BillingStatus::Declined => Self::Declined,
        }
    }
}

impl From<domain::Order> for Order {
    fn from(order_aggregate: domain::Order) -> Self {
        let order_snapshot = order_aggregate.into_snapshot();

        Self {
            id: order_snapshot.id.as_uuid(),
            order_number: order_snapshot.checkout.order_number.into_string(),
            sales_channel: order_snapshot.checkout.sales_channel.into(),
            fulfillment_method: order_snapshot.checkout.fulfillment_method.into(),
            tax_rate_bps: order_snapshot.checkout.tax_rate_bps.basis_points(),
            shipping: money::dollars(order_snapshot.checkout.shipping),
            items_count: order_snapshot.checkout.items_count,
            total_quantity: order_snapshot.checkout.total_quantity.units(),
            subtotal: money::dollars(order_snapshot.checkout.subtotal),
            discount: money::dollars(order_snapshot.checkout.discount),
            tax: money::dollars(order_snapshot.checkout.tax),
            confirmed_at: order_snapshot.milestones.confirmed_at,
            paid_at: order_snapshot.milestones.paid_at,
            cancelled_at: order_snapshot.milestones.cancelled_at,
            refunded_at: order_snapshot.milestones.refunded_at,
            completed_at: order_snapshot.milestones.completed_at,

            customer_id: order_snapshot.customer_id.as_uuid(),
            status: order_snapshot.status.into(),
            version: order_snapshot.version.revision(),
            currency: order_snapshot.currency.into_string(),
            total: money::dollars(order_snapshot.total),
            items: order_snapshot.items.into_iter().map(Into::into).collect(),
            created_at: order_snapshot.created_at,
            updated_at: order_snapshot.updated_at,
        }
    }
}

impl From<domain::OrderItem> for OrderItem {
    fn from(order_item: domain::OrderItem) -> Self {
        Self {
            product_id: order_item.product_id.as_uuid(),
            id: order_item.id.as_uuid(),
            sku: order_item.sku.into_string(),
            title: order_item.title,
            description: order_item.description,
            brand: order_item.brand,
            model: order_item.model,
            category: order_item.category,
            image_urls: order_item.image_urls,
            attributes: order_item.attributes,
            list_price: money::dollars(order_item.list_price),
            unit_price: money::dollars(order_item.unit_price),
            quantity: order_item.quantity.units(),
            subtotal: money::dollars(order_item.subtotal),
            discount: money::dollars(order_item.discount),
            tax: money::dollars(order_item.tax),
            total: money::dollars(order_item.total),
        }
    }
}

impl From<domain::BillingOperation> for BillingOperation {
    fn from(billing_operation: domain::BillingOperation) -> Self {
        let billing_snapshot = billing_operation.into_snapshot();

        Self {
            id: billing_snapshot.id.as_uuid(),
            order_id: billing_snapshot.order_id.as_uuid(),
            kind: billing_snapshot.kind.into(),
            status: billing_snapshot.status.into(),
            payment_id: billing_snapshot.payment_id.map(|payment_id| payment_id.as_uuid()),
            amount: money::dollars(billing_snapshot.amount),
            currency: billing_snapshot.currency.into_string(),
        }
    }
}

/// Returns the link to the accepted payment or refund transaction.
pub(in crate::orders::api::http) fn billing_accepted(billing_operation_dto: BillingOperation) -> Response {
    let billing_operation_location = format!("{ORDERS_PATH}/{}/operations/{}", billing_operation_dto.order_id, billing_operation_dto.id);

    (
        StatusCode::ACCEPTED,
        [(header::LOCATION, billing_operation_location)],
        Json(billing_operation_dto),
    )
        .into_response()
}
