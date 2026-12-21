use super::responses::{DeliveryAddress, FulfillmentMethod, OrderStatus, Recipient, SalesChannel};
use crate::orders::api::http::constants::NONEMPTY_COMMAND_BODY_ERROR;
use crate::orders::api::http::money;
use crate::orders::usecase::{self, OrdersError};
use axum::body::to_bytes;
use axum::extract::{FromRequest, Request};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// A catalog product and the quantity requested.
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::orders::api::http) struct RequestedProduct {
    /// ID of the product in the catalog.
    pub product_id: Uuid,
    /// Number of units requested. Must be positive.
    pub quantity: u32,
}

/// The service assigns the order ID and looks up prices for the requested products.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::orders::api::http) struct CreateOrderRequest {
    /// Channel used at checkout.
    sales_channel: SalesChannel,
    /// Pickup or courier delivery.
    fulfillment_method: FulfillmentMethod,
    /// Fictional recipient, local demo only.
    recipient: Recipient,
    /// Required for courier and omitted for pickup.
    #[schema(inline)]
    delivery_address: Option<DeliveryAddress>,
    /// ID of the customer placing the order.
    customer_id: Uuid,
    /// Products and quantities requested from the catalog.
    items: Vec<RequestedProduct>,
}

/// Filters and cursor for listing a customer's orders.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(in crate::orders::api::http) struct CustomerOrders {
    /// ID of the customer whose orders to list.
    pub customer_id: Uuid,
    /// Exclude cancelled and completed orders when true. Defaults to false.
    #[serde(default)]
    pub active_only: bool,
    /// Last order ID from the previous page. Omit for the first page.
    pub before: Option<Uuid>,
    /// Maximum orders to return. Omit to use the service's configured page limit.
    pub limit: Option<u32>,
}

/// Public filters for full-text search.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(in crate::orders::api::http) struct SearchOrders {
    #[param(ignore)]
    pub cursor: Option<String>,
    #[param(ignore)]
    pub page: Option<u32>,
    /// Phrase prefix in a title, description or model.
    pub query: Option<String>,
    /// Exact order UUID.
    pub order_id: Option<Uuid>,
    /// Store reference for this order.
    pub order_number: Option<String>,
    /// Exact customer UUID.
    pub customer_id: Option<Uuid>,
    /// Purchased product UUID.
    pub product_id: Option<Uuid>,
    /// Exact stock keeping unit.
    pub sku: Option<String>,
    /// Exact product title.
    pub title: Option<String>,
    /// Manufacturer.
    pub brand: Option<String>,
    /// Catalog category.
    pub category: Option<String>,
    /// Indexed order status.
    pub status: Option<OrderStatus>,
    /// Three-letter currency code.
    pub currency: Option<String>,
    /// Channel used at checkout.
    pub sales_channel: Option<SalesChannel>,
    /// Pickup or courier delivery.
    pub fulfillment_method: Option<FulfillmentMethod>,
    /// Minimum order total in USD, for example 1599.00.
    pub min_total: Option<String>,
    /// Maximum order total in USD, for example 1599.00.
    pub max_total: Option<String>,
    /// Minimum discounted unit price in USD, for example 1599.00.
    pub min_unit_price: Option<String>,
    /// Maximum discounted unit price in USD, for example 1599.00.
    pub max_unit_price: Option<String>,
    /// Minimum units on one line.
    pub min_quantity: Option<u32>,
    /// Maximum units on one line.
    pub max_quantity: Option<u32>,
    /// Inclusive creation time lower bound.
    pub from: Option<DateTime<Utc>>,
    /// Inclusive creation time upper bound.
    pub to: Option<DateTime<Utc>>,
    /// Inclusive update time lower bound.
    pub updated_from: Option<DateTime<Utc>>,
    /// Inclusive update time upper bound.
    pub updated_to: Option<DateTime<Utc>>,
    /// created_at (default) or updated_at.
    pub sort_by: Option<String>,
    /// desc (default) or asc.
    pub sort_order: Option<String>,
    /// Maximum results per page.
    pub limit: Option<u32>,
}

impl TryFrom<CreateOrderRequest> for usecase::CreateOrderCommand {
    type Error = OrdersError;

    fn try_from(create_order_request_dto: CreateOrderRequest) -> Result<Self, Self::Error> {
        let requested_products = create_order_request_dto
            .items
            .into_iter()
            .map(|requested_product_dto| {
                Ok(usecase::RequestedProduct {
                    product_id: requested_product_dto.product_id.into(),
                    quantity: requested_product_dto
                        .quantity
                        .try_into()
                        .map_err(|_| OrdersError::Invalid(usecase::INVALID_ORDER_QUANTITY_OR_DUPLICATE_PRODUCT))?,
                })
            })
            .collect::<Result<Vec<_>, OrdersError>>()?;

        Ok(Self {
            customer_id: create_order_request_dto.customer_id.into(),
            sales_channel: create_order_request_dto.sales_channel.into(),
            fulfillment_method: create_order_request_dto.fulfillment_method.into(),
            delivery: crate::orders::domain::DeliveryDetails {
                recipient: create_order_request_dto.recipient.try_into()?,
                delivery_address: create_order_request_dto.delivery_address.map(TryInto::try_into).transpose()?,
            },
            items: requested_products,
        })
    }
}

impl From<CustomerOrders> for usecase::ListCustomerOrdersQuery {
    fn from(customer_orders_query_dto: CustomerOrders) -> Self {
        Self {
            customer_id: customer_orders_query_dto.customer_id.into(),
            before: customer_orders_query_dto.before.map(Into::into),
            active_only: customer_orders_query_dto.active_only,
            limit: customer_orders_query_dto.limit,
        }
    }
}

impl TryFrom<SearchOrders> for usecase::SearchOrdersQuery {
    type Error = OrdersError;

    fn try_from(search_orders_query_dto: SearchOrders) -> Result<Self, OrdersError> {
        Ok(Self {
            query: search_orders_query_dto.query,
            order_id: search_orders_query_dto.order_id.map(Into::into),
            order_number: search_orders_query_dto.order_number,
            customer_id: search_orders_query_dto.customer_id.map(Into::into),
            product_id: search_orders_query_dto.product_id.map(Into::into),
            sku: search_orders_query_dto
                .sku
                .map(TryInto::try_into)
                .transpose()
                .map_err(|_| OrdersError::Invalid(usecase::INVALID_SEARCH_FILTER))?,
            title: search_orders_query_dto.title,
            brand: search_orders_query_dto.brand,
            category: search_orders_query_dto.category,
            status: search_orders_query_dto.status.map(Into::into),
            currency: search_orders_query_dto.currency,
            sales_channel: search_orders_query_dto.sales_channel.map(Into::into),
            fulfillment_method: search_orders_query_dto.fulfillment_method.map(Into::into),
            min_total: search_orders_query_dto.min_total.as_deref().map(money::cents).transpose()?,
            max_total: search_orders_query_dto.max_total.as_deref().map(money::cents).transpose()?,
            min_unit_price: search_orders_query_dto.min_unit_price.as_deref().map(money::cents).transpose()?,
            max_unit_price: search_orders_query_dto.max_unit_price.as_deref().map(money::cents).transpose()?,
            min_quantity: search_orders_query_dto
                .min_quantity
                .map(TryInto::try_into)
                .transpose()
                .map_err(|_| OrdersError::Invalid(usecase::INVALID_SEARCH_FILTER))?,
            max_quantity: search_orders_query_dto
                .max_quantity
                .map(TryInto::try_into)
                .transpose()
                .map_err(|_| OrdersError::Invalid(usecase::INVALID_SEARCH_FILTER))?,
            from: search_orders_query_dto.from,
            to: search_orders_query_dto.to,
            updated_from: search_orders_query_dto.updated_from,
            updated_to: search_orders_query_dto.updated_to,
            sort_by: search_orders_query_dto.sort_by,
            sort_order: search_orders_query_dto.sort_order,
            limit: search_orders_query_dto.limit,
            cursor: search_orders_query_dto.cursor,
            page: search_orders_query_dto.page,
        })
    }
}

/// Order actions take their order ID from the path and accept no body.
pub(in crate::orders::api::http) struct EmptyBody;

impl<S: Send + Sync> FromRequest<S> for EmptyBody {
    type Rejection = OrdersError;

    async fn from_request(http_request: Request, _state: &S) -> Result<Self, Self::Rejection> {
        if !matches!(to_bytes(http_request.into_body(), 1).await, Ok(bytes) if bytes.is_empty()) {
            return Err(OrdersError::Invalid(NONEMPTY_COMMAND_BODY_ERROR));
        }

        Ok(Self)
    }
}
