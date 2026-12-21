use super::constants::{
    BILLING_OPERATION_PATH, CANCEL_ORDER_PATH, COMPLETE_ORDER_PATH, CONFIRM_ORDER_PATH, ORDER_PATH, ORDERS_PATH, ORDERS_SEARCH_PAGE_PATH, ORDERS_SEARCH_PATH,
    PAY_ORDER_PATH,
};
use super::controller::{commands, queries};
use crate::orders::usecase::{
    CancelOrderCommandHandler, CompleteOrderCommandHandler, ConfirmOrderCommandHandler, CreateOrderCommandHandler, GetBillingOperationQueryHandler,
    GetOrderQueryHandler, ListCustomerOrdersQueryHandler, PayOrderCommandHandler, SearchOrdersQueryHandler,
};
use axum::{
    Router,
    routing::{get, post},
};
use std::sync::Arc;

/// Each route receives only its own application handler.
#[derive(Clone)]
pub struct OrderHandlers {
    pub create_order_command_handler: Arc<CreateOrderCommandHandler>,
    pub confirm_order_command_handler: Arc<ConfirmOrderCommandHandler>,
    pub pay_order_command_handler: Arc<PayOrderCommandHandler>,
    pub cancel_order_command_handler: Arc<CancelOrderCommandHandler>,
    pub complete_order_command_handler: Arc<CompleteOrderCommandHandler>,
    pub get_order_query_handler: Arc<GetOrderQueryHandler>,
    pub list_customer_orders_query_handler: Arc<ListCustomerOrdersQueryHandler>,
    pub get_billing_operation_query_handler: Arc<GetBillingOperationQueryHandler>,
}

/// Bind each route to its handler and reserve the search path even when search is disabled.
pub fn orders_routes(order_handlers: OrderHandlers, search_orders_query_handler: Option<Arc<SearchOrdersQueryHandler>>) -> Router {
    let orders_router = Router::new()
        .route(
            ORDERS_PATH,
            post(commands::create_order).with_state(order_handlers.create_order_command_handler),
        )
        .route(
            CONFIRM_ORDER_PATH,
            post(commands::confirm_order).with_state(order_handlers.confirm_order_command_handler),
        )
        .route(PAY_ORDER_PATH, post(commands::pay_order).with_state(order_handlers.pay_order_command_handler))
        .route(
            CANCEL_ORDER_PATH,
            post(commands::cancel_order).with_state(order_handlers.cancel_order_command_handler),
        )
        .route(
            COMPLETE_ORDER_PATH,
            post(commands::complete_order).with_state(order_handlers.complete_order_command_handler),
        )
        .route(
            ORDERS_PATH,
            get(queries::list_customer_orders).with_state(order_handlers.list_customer_orders_query_handler),
        )
        .route(ORDER_PATH, get(queries::get_order).with_state(order_handlers.get_order_query_handler))
        .route(
            BILLING_OPERATION_PATH,
            get(queries::get_billing_operation).with_state(order_handlers.get_billing_operation_query_handler),
        );

    match search_orders_query_handler {
        Some(search_orders_query_handler) => orders_router
            .route(
                ORDERS_SEARCH_PAGE_PATH,
                get(queries::search_orders_page).with_state(search_orders_query_handler.clone()),
            )
            .route(ORDERS_SEARCH_PATH, get(queries::search_orders).with_state(search_orders_query_handler)),
        None => orders_router.route(ORDERS_SEARCH_PATH, get(queries::search_disabled)),
    }
}
