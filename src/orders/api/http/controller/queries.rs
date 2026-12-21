use crate::infra::http_errors::{ApiPath, ApiQuery, ErrorResponse};
use crate::orders::api::http::constants::{CURSOR_ON_PAGED_SEARCH, PAGE_NUMBER_ON_CURSOR_SEARCH};
use crate::orders::api::http::dto::requests::{CustomerOrders, SearchOrders};
use crate::orders::api::http::dto::responses::{BillingOperation, CursorOrders, Order, OrderDetails, PagedOrders};
use crate::orders::usecase::{
    GetBillingOperationQuery, GetBillingOperationQueryHandler, GetOrderQuery, GetOrderQueryHandler, ListCustomerOrdersQueryHandler, OrdersError,
    SearchOrdersQueryHandler,
};
use axum::{Json, extract::State, http::StatusCode};
use std::sync::Arc;
use uuid::Uuid;

/// Get an order.
///
/// Retrieve the current order state, including the prices recorded at checkout and the order total.
#[utoipa::path(
    get, path = "/api/v1/orders/{order_id}", operation_id = "get_order",
    params(("order_id" = Uuid, Path, description = "ID of the order to retrieve.")),
    responses(
        (status = 200, description = "Order with private delivery details. Local demo only.", body = OrderDetails),
        (status = 400, description = "Invalid order ID.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.get_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn get_order(
    State(get_order_query_handler): State<Arc<GetOrderQueryHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
) -> Result<Json<OrderDetails>, OrdersError> {
    let (order_aggregate, delivery) = get_order_query_handler.handle(GetOrderQuery { order_id: order_id.into() }).await?;

    Ok(Json(OrderDetails {
        order: order_aggregate.into(),
        recipient: delivery.recipient.into(),
        delivery_address: delivery.delivery_address.map(Into::into),
    }))
}

/// List a customer's orders.
///
/// Return a page of orders, newest first. To fetch the next page, pass the last order ID from
/// the current page as `before`. Set `active_only=true` to exclude cancelled and completed orders.
#[utoipa::path(
    get, path = "/api/v1/orders", operation_id = "list_customer_orders",
    params(CustomerOrders),
    responses(
        (status = 200, description = "Page of matching orders. An empty array indicates no more matches.", body = [Order]),
        (status = 400, description = "Invalid customer ID or pagination parameters.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.list_customer_orders", skip_all)]
pub(in crate::orders::api::http) async fn list_customer_orders(
    State(list_customer_orders_query_handler): State<Arc<ListCustomerOrdersQueryHandler>>,
    ApiQuery(customer_orders_query_dto): ApiQuery<CustomerOrders>,
) -> Result<Json<Vec<Order>>, OrdersError> {
    let customer_orders = list_customer_orders_query_handler.handle(customer_orders_query_dto.into()).await?;

    Ok(Json(customer_orders.into_iter().map(Into::into).collect()))
}

/// Get a billing operation.
///
/// Poll the URL returned in `Location` to check a payment or refund. An operation is
/// `pending` until it reaches `succeeded` or `declined`.
#[utoipa::path(
    get, path = "/api/v1/orders/{order_id}/operations/{operation_id}", operation_id = "get_billing_operation",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order associated with the billing operation."),
        ("operation_id" = Uuid, Path, description = "ID of the payment or refund operation."),
    ),
    responses(
        (status = 200, description = "Current billing operation and status.", body = BillingOperation),
        (status = 400, description = "Invalid order or operation ID.", body = ErrorResponse),
        (status = 404, description = "Billing operation not found for the specified order.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.get_billing_operation", skip_all, fields(%order_id, operation_id = %billing_operation_id))]
pub(in crate::orders::api::http) async fn get_billing_operation(
    State(get_billing_operation_query_handler): State<Arc<GetBillingOperationQueryHandler>>,
    ApiPath((order_id, billing_operation_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<Json<BillingOperation>, OrdersError> {
    let billing_operation = get_billing_operation_query_handler
        .handle(GetBillingOperationQuery {
            order_id: order_id.into(),
            billing_operation_id: billing_operation_id.into(),
        })
        .await?;

    Ok(Json(billing_operation.into()))
}

/// Search with a cursor.
///
/// Search product titles, descriptions and models. Keep filters and sorting unchanged between requests.
#[utoipa::path(
    get, path = "/api/v1/orders/search", operation_id = "search_orders",
    params(SearchOrders, ("cursor" = Option<String>, Query, description = "Continuation token from the preceding response")),
    responses(
        (status = 200, description = "Matching commercial snapshots.", body = CursorOrders),
        (status = 400, description = "Invalid search parameters.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "Elasticsearch is unavailable or the service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.search_orders", skip_all)]
pub(in crate::orders::api::http) async fn search_orders(
    State(search_orders_query_handler): State<Arc<SearchOrdersQueryHandler>>,
    ApiQuery(search_orders_query_dto): ApiQuery<SearchOrders>,
) -> Result<Json<CursorOrders>, OrdersError> {
    if search_orders_query_dto.page.is_some() {
        return Err(OrdersError::Invalid(PAGE_NUMBER_ON_CURSOR_SEARCH));
    }

    let (order_projections, next_cursor) = search_orders_query_handler.cursor(search_orders_query_dto.try_into()?).await?;

    Ok(Json(CursorOrders {
        orders: order_projections.into_iter().map(|order_projection| Order::from(order_projection.into_order())).collect(),
        next_cursor,
    }))
}

/// Search by page number.
///
/// Return an exact count and a numbered page within the first 10,000 hits.
#[utoipa::path(
    get, path = "/api/v1/orders/search/page", operation_id = "search_orders_page",
    params(SearchOrders, ("page" = Option<u32>, Query, description = "Page number starting at one")),
    responses(
        (status = 200, description = "Matching commercial snapshots.", body = PagedOrders),
        (status = 400, description = "Invalid search parameters.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "Elasticsearch is unavailable or the service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.search_orders_page", skip_all)]
pub(in crate::orders::api::http) async fn search_orders_page(
    State(search_orders_query_handler): State<Arc<SearchOrdersQueryHandler>>,
    ApiQuery(search_orders_query_dto): ApiQuery<SearchOrders>,
) -> Result<Json<PagedOrders>, OrdersError> {
    if search_orders_query_dto.cursor.is_some() {
        return Err(OrdersError::Invalid(CURSOR_ON_PAGED_SEARCH));
    }

    let (order_projections, page, total) = search_orders_query_handler.page(search_orders_query_dto.try_into()?).await?;

    Ok(Json(PagedOrders {
        orders: order_projections.into_iter().map(|order_projection| Order::from(order_projection.into_order())).collect(),
        page,
        total,
    }))
}

/// Reserves a static search path when the projection is turned off.
pub(in crate::orders::api::http) async fn search_disabled() -> StatusCode {
    StatusCode::NOT_FOUND
}
