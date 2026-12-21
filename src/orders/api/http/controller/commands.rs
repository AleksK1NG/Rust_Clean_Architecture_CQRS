use crate::infra::http_errors::{ApiJson, ApiPath, ErrorResponse};
use crate::orders::api::http::constants::ORDERS_PATH;
use crate::orders::api::http::dto::requests::{CreateOrderRequest, EmptyBody};
use crate::orders::api::http::dto::responses::{BillingOperation, Order, billing_accepted};
use crate::orders::usecase::{
    CancelOrderCommand, CancelOrderCommandHandler, CancelOrderResult, CompleteOrderCommand, CompleteOrderCommandHandler, ConfirmOrderCommand,
    ConfirmOrderCommandHandler, CreateOrderCommandHandler, OrdersError, PayOrderCommand, PayOrderCommandHandler,
};
use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use std::sync::Arc;
use uuid::Uuid;

/// Create an order.
///
/// The service assigns a new UUID v7 and records current catalog prices on every successful request.
#[utoipa::path(
    post, path = "/api/v1/orders",
    request_body = CreateOrderRequest,
    responses(
        (status = 201, description = "Order created.", body = Order,
            headers(("Location" = String, description = "Relative URL of the created order."))),
        (status = 400, description = "Invalid customer, delivery details or line items.", body = ErrorResponse),
        (status = 422, description = "A requested product is unavailable.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "Catalog is unavailable or the service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.create_order", skip_all)]
pub(in crate::orders::api::http) async fn create_order(
    State(create_order_command_handler): State<Arc<CreateOrderCommandHandler>>,
    ApiJson(create_order_request_dto): ApiJson<CreateOrderRequest>,
) -> Result<impl IntoResponse, OrdersError> {
    let order_aggregate = create_order_command_handler.handle(create_order_request_dto.try_into()?).await?;

    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, format!("{ORDERS_PATH}/{}", order_aggregate.id()))],
        Json(Order::from(order_aggregate)),
    ))
}

/// Confirm an order.
///
/// Move an order from `created` to `confirmed` so it can be paid. Send an empty body.
#[utoipa::path(
    post, path = "/api/v1/orders/{order_id}/confirm",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order to confirm."),
    ),
    responses(
        (status = 200, description = "Order confirmed.", body = Order),
        (status = 400, description = "Invalid order ID or a non-empty request body.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 409, description = "Only orders in the created state can be confirmed.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.confirm_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn confirm_order(
    State(confirm_order_command_handler): State<Arc<ConfirmOrderCommandHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
    _: EmptyBody,
) -> Result<Json<Order>, OrdersError> {
    let order_aggregate = confirm_order_command_handler.handle(ConfirmOrderCommand { order_id: order_id.into() }).await?;

    Ok(Json(order_aggregate.into()))
}

/// Start a payment.
///
/// Move a confirmed order to `payment_pending` and queue payment for its full amount. Send an
/// empty body. Poll `Location` for the latest billing status.
#[utoipa::path(
    post, path = "/api/v1/orders/{order_id}/pay",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order to pay."),
    ),
    responses(
        (status = 202, description = "Payment accepted for asynchronous processing.", body = BillingOperation,
            headers(("Location" = String, description = "Relative URL for checking the payment status."))),
        (status = 400, description = "Invalid order ID or a non-empty request body.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 409, description = "Only confirmed orders can be paid.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.pay_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn pay_order(
    State(pay_order_command_handler): State<Arc<PayOrderCommandHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
    _: EmptyBody,
) -> Result<Response, OrdersError> {
    let payment_operation = pay_order_command_handler.handle(PayOrderCommand { order_id: order_id.into() }).await?;

    Ok(billing_accepted(payment_operation.into()))
}

/// Cancel an order.
///
/// Cancel a created or confirmed order immediately. For a paid order, move it to
/// `refund_pending` and queue a full refund. Poll `Location` for the refund status.
/// Send an empty body.
#[utoipa::path(
    post, path = "/api/v1/orders/{order_id}/cancel",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order to cancel."),
    ),
    responses(
        (status = 200, description = "Created or confirmed order cancelled immediately.", body = Order),
        (status = 202, description = "Full refund of the paid order accepted for asynchronous processing.", body = BillingOperation,
            headers(("Location" = String, description = "Relative URL for checking the refund status."))),
        (status = 400, description = "Invalid order ID or a non-empty request body.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 409, description = "Only created, confirmed, or paid orders can be cancelled.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.cancel_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn cancel_order(
    State(cancel_order_command_handler): State<Arc<CancelOrderCommandHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
    _: EmptyBody,
) -> Result<Response, OrdersError> {
    match cancel_order_command_handler.handle(CancelOrderCommand { order_id: order_id.into() }).await? {
        CancelOrderResult::Cancelled(order_aggregate) => Ok(Json(Order::from(order_aggregate)).into_response()),
        CancelOrderResult::RefundRequested(refund_operation) => Ok(billing_accepted(refund_operation.into())),
    }
}

/// Complete an order.
///
/// Move a paid order to `completed`. Send an empty body.
#[utoipa::path(
    post, path = "/api/v1/orders/{order_id}/complete",
    params(
        ("order_id" = Uuid, Path, description = "ID of the order to complete."),
    ),
    responses(
        (status = 200, description = "Paid order completed.", body = Order),
        (status = 400, description = "Invalid order ID or a non-empty request body.", body = ErrorResponse),
        (status = 404, description = "Order not found.", body = ErrorResponse),
        (status = 409, description = "Only paid orders can be completed.", body = ErrorResponse),
        (status = 500, description = "Internal server error.", body = ErrorResponse),
        (status = 503, description = "The service is shutting down.", body = ErrorResponse),
        (status = 504, description = "The request deadline expired.", body = ErrorResponse),
    ),
)]
#[tracing::instrument(name = "OrdersController.complete_order", skip_all, fields(%order_id))]
pub(in crate::orders::api::http) async fn complete_order(
    State(complete_order_command_handler): State<Arc<CompleteOrderCommandHandler>>,
    ApiPath(order_id): ApiPath<Uuid>,
    _: EmptyBody,
) -> Result<Json<Order>, OrdersError> {
    let order_aggregate = complete_order_command_handler.handle(CompleteOrderCommand { order_id: order_id.into() }).await?;

    Ok(Json(order_aggregate.into()))
}
