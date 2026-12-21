// Import the generated path descriptors directly to preserve untagged operations after splitting handlers.
use super::controller::commands::{__path_cancel_order, __path_complete_order, __path_confirm_order, __path_create_order, __path_pay_order};
use super::controller::queries::{
    __path_get_billing_operation, __path_get_order, __path_list_customer_orders, __path_search_orders, __path_search_orders_page,
};
use super::dto::requests::{CreateOrderRequest, RequestedProduct};
use super::dto::responses::{
    BillingKind, BillingOperation, BillingStatus, CursorOrders, DeliveryAddress, FulfillmentMethod, Order, OrderDetails, OrderItem, OrderStatus, PagedOrders,
    Recipient, SalesChannel,
};
use crate::infra::http_errors::ErrorResponse;
use utoipa::OpenApi;

/// HTTP order service schema.
#[derive(OpenApi)]
#[openapi(
    paths(
        create_order,
        get_order,
        list_customer_orders,
        confirm_order,
        pay_order,
        cancel_order,
        complete_order,
        get_billing_operation,
        search_orders,
        search_orders_page
    ),
    components(schemas(
        Order,
        OrderStatus,
        OrderItem,
        ErrorResponse,
        BillingKind,
        BillingStatus,
        BillingOperation,
        CreateOrderRequest,
        RequestedProduct,
        OrderDetails,
        CursorOrders,
        PagedOrders,
        Recipient,
        DeliveryAddress,
        SalesChannel,
        FulfillmentMethod
    )),
    info(
        title = "Orders API",
        description = "Create and manage orders, track payments and refunds, and search orders when search is enabled.\n\n\
            **Microservice author**\n\n\
            Alexander Bryksin · [alexander.bryksin57@gmail.com](mailto:alexander.bryksin57@gmail.com) · \
            [GitHub](https://github.com/AleksK1NG) · [LinkedIn](https://www.linkedin.com/in/alexander-bryksin/)",
        contact(name = "Alexander Bryksin", email = "alexander.bryksin57@gmail.com", url = "https://github.com/AleksK1NG")
    )
)]
pub struct OrdersApiDoc;
