//! Order lifecycle, concurrent commands and recovery after lost provider replies.

mod http;

use super::constants::{
    AVAILABLE_FIELD, BILLING_SERVICE, BUILD_ORDER_SERVICES_ERROR, BUILD_REQUEST_ERROR, CANCEL_ACTION, CANCELLED_EVENT, CANCELLED_VERSION,
    CATALOG_ADDRESS_ERROR, CATALOG_CLIENT_ERROR, CATALOG_LISTENER_ERROR, CATALOG_PATH, CATALOG_SERVICE, CATALOG_URL_ERROR, CHECK_PAUSED_ERROR, CLAIM_ERROR,
    COMPLETE_ACTION, CONFIRM_ACTION, CONFIRM_FIRST_ORDER_ERROR, CONFIRM_ORDER_ERROR, CONFIRM_SECOND_ORDER_ERROR, CONFIRMED_EVENT, CONFIRMED_VERSION,
    CORRUPT_TOTAL_ERROR, COUNT_BILLING_ERROR, COUNT_ORDERS_ERROR, CREATE_AFTER_ROLLBACK_ERROR, CREATE_CANCELLATION_ORDER_ERROR, CREATE_COMPLETION_ORDER_ERROR,
    CREATE_HTTP_CANCELLATION_ERROR, CREATE_HTTP_ORDER_ERROR, CREATE_ORDER_ERROR, CREATED_EVENT, CREATED_VERSION, CURRENCY_FIELD, CURRENT_UPDATE_ERROR,
    DECODE_RESPONSE_ERROR, DUPLICATE_BILLING_ERROR, DUPLICATE_PRODUCT_MESSAGE, EMPTY_JSON_OBJECT, EPHEMERAL_ADDRESS, EXPECTED_DUPLICATE_PRODUCT,
    FIRST_ORDER_ERROR, FIRST_PAYMENT_ERROR, GET_CANCELLED_ORDER_ERROR, GET_CONNECTION_ERROR, GET_PAID_ORDER_ERROR, GET_PAYMENT_ERROR, HTTP_CLIENT_ERROR,
    HTTP_PAYMENT_ERROR, ID_FIELD, INVALID_BILLING_LOCATION, LAPTOP_NAME, LIST_ACTIVE_ORDERS_ERROR, LOCK_BILLING_OPERATIONS_ERROR, LOST_PAYMENT_REPLY_ERROR,
    LOST_PROVIDER_RESPONSE, LOST_REFUND_REPLY_ERROR, MISSING_BILLING_LOCATION, MISSING_EXPIRED_PAYMENT, MISSING_PENDING_PAYMENT, PAID_EVENT, PAID_VERSION,
    PAUSED_ERROR, PAY_ACTION, PAY_ORDER_ERROR, PAYMENT_REQUESTED_EVENT, PAYMENT_REQUESTED_VERSION, PRICE_FIELD, PROCESS_SECOND_PAYMENT_ERROR, PRODUCT_NAME,
    PRODUCT_SKU, READ_AFTER_RACE_ERROR, READ_AFTER_ROLLBACK_ERROR, READ_BODY_ERROR, READ_OUTBOX_ERROR, RECLAIM_ERROR, RECOVER_PAYMENT_ERROR,
    RECOVER_REFUND_ERROR, REFUND_REQUESTED_EVENT, REFUND_REQUESTED_VERSION, REJECT_OUTBOX_ERROR, REQUEST_PAYMENT_ERROR, RESTORE_ORDERS_ERROR,
    RESTORE_OUTBOX_ERROR, ROW_COUNTS_ERROR, RUN_MIGRATIONS_ERROR, SECOND_ORDER_ERROR, SECOND_PAYMENT_ERROR, SEND_REQUEST_ERROR, SETTLE_HTTP_PAYMENT_ERROR,
    SETTLE_PAYMENT_ERROR, SIMULATE_DATABASE_FAILURE_ERROR, SIMULATE_MISMATCH_ERROR, SKU_FIELD, STALE_UPDATE_ERROR, STORE_UNKNOWN_BILLING_ERROR,
    STORE_UNKNOWN_ORDER_ERROR, SUBMIT_HTTP_PAYMENT_ERROR, SUBMIT_PAYMENT_ERROR, TEST_APPLICATION_NAME, UNKNOWN_BILLING_STATUS, UNSUPPORTED_ACTION,
    USD_CURRENCY,
};
use super::queries::{
    ALLOW_CREATED_EVENT_SQL, CHECK_PAUSED_SQL, CORRUPT_BILLING_AMOUNT_SQL, CORRUPT_ORDER_TOTAL_SQL, COUNT_BILLING_OPERATIONS_SQL, COUNT_CUSTOMER_ORDERS_SQL,
    COUNT_ORDERS_AND_EVENTS_SQL, CREATION_IS_ATOMIC_SQL, HIDE_ORDERS_TABLE_SQL, INSERT_UNKNOWN_BILLING_SQL, PAYMENT_IS_ATOMIC_SQL, REJECT_CREATED_EVENT_SQL,
    RESTORE_ORDERS_TABLE_SQL, SELECT_ORDER_EVENTS_SQL, UPDATE_UNKNOWN_ORDER_STATUS_SQL,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use orders_service::app::OrderServices;
use orders_service::orders::api::http::orders_routes;
use orders_service::orders::domain::{BillingKind, BillingOperation, BillingOperationId, BillingStatus, Order, OrderError, OrderId, OrderStatus, ProductId};
use orders_service::orders::domain::{DeliveryDetails, FulfillmentMethod, Recipient, SalesChannel};
use orders_service::orders::ports::{BillingClient, BillingRepository, CatalogClient, CatalogProduct, OrdersRepository};
use orders_service::orders::repository::{BillingPgRepository, OrdersPgRepository};
use orders_service::orders::usecase::{
    BillingReconciliation, CancelOrderCommand, CancelOrderResult, CompleteOrderCommand, ConfirmOrderCommand, CreateOrderCommand, GetBillingOperationQuery,
    GetOrderQuery, ListCustomerOrdersQuery, OrdersError, PayOrderCommand, RequestedProduct,
};
use orders_service::outbox::repository::outbox_pg_repository::OutboxPgRepository;
use pg_pool::{DbError, DbExecutorExt, transaction_context};
use serde_json::json;
use tower::ServiceExt;
use uuid::Uuid;

use super::fixtures::{PostgresFixture, app_config};

static ORDERS_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations/orders");

struct TestCatalog;

#[async_trait]
impl CatalogClient for TestCatalog {
    async fn lookup_products(&self, product_ids: &[ProductId]) -> Result<Vec<CatalogProduct>, OrdersError> {
        Ok(product_ids
            .iter()
            .map(|product_id| CatalogProduct {
                id: *product_id,
                sku: PRODUCT_SKU.to_owned().try_into().unwrap(),
                description: "Test laptop".into(),
                brand: "Apple".into(),
                model: "Pro".into(),
                category: "Laptops".into(),
                image_urls: vec!["https://example.test/laptop.svg".into()],
                attributes: Default::default(),
                list_price: 159_900.try_into().unwrap(),
                title: PRODUCT_NAME.to_owned(),
                unit_price: 159_900.try_into().unwrap(),
                currency: USD_CURRENCY.to_owned().try_into().unwrap(),
                available: true,
            })
            .collect())
    }
}

#[derive(Default)]
struct LosingBilling {
    operations: Mutex<HashMap<BillingOperationId, BillingKind>>,
}

#[async_trait]
impl BillingClient for LosingBilling {
    async fn get_operation_status(&self, billing_operation_id: BillingOperationId) -> Result<Option<BillingStatus>, OrdersError> {
        let operations = self.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR);

        Ok(operations.contains_key(&billing_operation_id).then_some(BillingStatus::Succeeded))
    }

    async fn submit_operation(&self, billing_operation: &BillingOperation) -> Result<BillingStatus, OrdersError> {
        let previous_billing_kind = {
            let mut operations = self.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR);

            operations.insert(billing_operation.id(), billing_operation.kind())
        };

        assert!(previous_billing_kind.is_none(), "{}", DUPLICATE_BILLING_ERROR);

        Err(OrdersError::dependency(BILLING_SERVICE, anyhow::anyhow!(LOST_PROVIDER_RESPONSE)))
    }
}

#[tokio::test]
async fn postgres_stores_unknown_statuses_and_app_rejects_them_when_reading() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let order = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.expect(CREATE_ORDER_ERROR);
    let order_id = order.id().as_uuid();

    services
        .handlers
        .get_order_query_handler
        .handle(GetOrderQuery { order_id: order.id() })
        .await
        .expect("read order before changing its status");

    let conn = fixture.pool.get_conn().await.expect(GET_CONNECTION_ERROR);

    let order_row = conn.query_one(UPDATE_UNKNOWN_ORDER_STATUS_SQL, &[&order_id]).await.expect(STORE_UNKNOWN_ORDER_ERROR);

    let order_error = Order::try_from(&order_row).unwrap_err();
    assert!(order_error.to_string().contains("future_order_status"), "{order_error}");

    let billing_operation_row = conn
        .query_one(INSERT_UNKNOWN_BILLING_SQL, &[&Uuid::now_v7(), &order_id, &UNKNOWN_BILLING_STATUS])
        .await
        .expect(STORE_UNKNOWN_BILLING_ERROR);

    let billing_error = BillingOperation::try_from(&billing_operation_row).unwrap_err();
    assert!(billing_error.to_string().contains(UNKNOWN_BILLING_STATUS), "{billing_error}");
}

#[tokio::test]
async fn missing_confirmation_time_pauses_payment_before_contacting_billing() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let payment = request_payment(&services).await;

    let conn = fixture.pool.get_conn().await.unwrap();

    conn.execute(super::queries::REMOVE_CONFIRMATION_TIME_SQL, &[&payment.order_id().as_uuid()]).await.unwrap();

    let reconciliation = services.reconciler.reconcile_next_pending_billing_operation().await;

    assert!(matches!(reconciliation, Err(OrdersError::InvalidStoredOrder(_))));
    assert!(fixture.billing.operations.lock().unwrap().is_empty());
    assert!(fixture.pool.executor().exists(CHECK_PAUSED_SQL, &[&payment.id().as_uuid()]).await.unwrap());
}

struct OrdersFixture {
    _postgres: PostgresFixture,
    pool: Arc<pg_pool::DbPool>,
    billing: Arc<LosingBilling>,
}

impl OrdersFixture {
    async fn start() -> Self {
        let postgres = PostgresFixture::start().await;

        pg_pool::run_migrations(&postgres.config, &ORDERS_MIGRATOR, TEST_APPLICATION_NAME).await.expect(RUN_MIGRATIONS_ERROR);

        let db_pool = postgres.pool().await;

        Self {
            _postgres: postgres,
            pool: db_pool,
            billing: Arc::default(),
        }
    }

    fn services(&self) -> OrderServices {
        let mut order_settings = app_config().orders;
        order_settings.billing_retry_ms = std::num::NonZeroU64::MIN;

        OrderServices::new(
            self.pool.clone(),
            Arc::new(OutboxPgRepository::new(self.pool.clone())),
            Arc::new(TestCatalog),
            self.billing.clone(),
            &order_settings,
        )
        .expect(BUILD_ORDER_SERVICES_ERROR)
    }
}

fn new_create_order_command() -> CreateOrderCommand {
    CreateOrderCommand {
        sales_channel: SalesChannel::Web,
        fulfillment_method: FulfillmentMethod::Pickup,
        delivery: DeliveryDetails {
            recipient: Recipient {
                first_name: "Alex".into(),
                last_name: "Example".into(),
                phone: "555-0101".into(),
                email: "alex@example.test".to_owned().try_into().unwrap(),
            },
            delivery_address: None,
        },
        customer_id: Uuid::now_v7().into(),
        items: vec![RequestedProduct {
            product_id: Uuid::now_v7().into(),
            quantity: 2.try_into().unwrap(),
        }],
    }
}

#[tokio::test]
async fn identical_requests_create_independent_orders() {
    let orders_fixture = OrdersFixture::start().await;
    let order_services = orders_fixture.services();
    let create_order_command = new_create_order_command();

    let (first_order_result, second_order_result) = tokio::join!(
        order_services.handlers.create_order_command_handler.handle(create_order_command.clone()),
        order_services.handlers.create_order_command_handler.handle(create_order_command)
    );

    let first_order = first_order_result.expect(FIRST_ORDER_ERROR);
    let second_order = second_order_result.expect(SECOND_ORDER_ERROR);

    assert_ne!(first_order.id(), second_order.id());
    assert_eq!(first_order.id().as_uuid().get_version_num(), 7);
    assert_eq!(second_order.id().as_uuid().get_version_num(), 7);
}

#[tokio::test]
async fn concurrent_commands_apply_once_and_billing_recovers_lost_replies() {
    let orders_fixture = OrdersFixture::start().await;
    let billing_client = &orders_fixture.billing;
    let order_services = orders_fixture.services();
    let create_order_command = new_create_order_command();

    let order = order_services
        .handlers
        .create_order_command_handler
        .handle(create_order_command.clone())
        .await
        .expect(CREATE_ORDER_ERROR);

    assert_eq!(order.total().cents(), 345_384);

    let (confirmation_result, competing_confirmation_result) = tokio::join!(
        order_services.handlers.confirm_order_command_handler.handle(ConfirmOrderCommand { order_id: order.id() }),
        order_services.handlers.confirm_order_command_handler.handle(ConfirmOrderCommand { order_id: order.id() })
    );

    assert!(matches!(
        (confirmation_result, competing_confirmation_result),
        (Ok(_), Err(OrdersError::Domain(OrderError::InvalidTransition))) | (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(_))
    ));

    let (payment_result, repeated_payment_result) = tokio::join!(
        order_services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id: order.id() }),
        order_services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id: order.id() })
    );

    let payment_operation = match (payment_result, repeated_payment_result) {
        (Ok(payment_operation), Err(OrdersError::Domain(OrderError::InvalidTransition)))
        | (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(payment_operation)) => payment_operation,
        command_results => panic!("expected one payment: {command_results:?}"),
    };

    assert!(matches!(
        order_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));

    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(LOST_PAYMENT_REPLY_ERROR),
        BillingReconciliation::Rescheduled
    );

    let restarted_services = orders_fixture.services();

    wait_until_due().await;

    assert_eq!(
        restarted_services.reconciler.reconcile_next_pending_billing_operation().await.expect(RECOVER_PAYMENT_ERROR),
        BillingReconciliation::Settled
    );

    assert_eq!(
        restarted_services
            .handlers
            .get_order_query_handler
            .handle(GetOrderQuery { order_id: order.id() })
            .await
            .expect(GET_PAID_ORDER_ERROR)
            .0
            .status(),
        OrderStatus::Paid
    );
    assert_eq!(
        restarted_services
            .handlers
            .get_billing_operation_query_handler
            .handle(GetBillingOperationQuery {
                order_id: order.id(),
                billing_operation_id: payment_operation.id()
            })
            .await
            .expect(GET_PAYMENT_ERROR)
            .status(),
        BillingStatus::Succeeded
    );

    let (refund_result, repeated_refund_result) = tokio::join!(
        restarted_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() }),
        order_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() })
    );

    let refund_operation = match (refund_result, repeated_refund_result) {
        (Ok(CancelOrderResult::RefundRequested(refund_operation)), Err(OrdersError::Domain(OrderError::InvalidTransition)))
        | (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(CancelOrderResult::RefundRequested(refund_operation))) => refund_operation,
        command_results => panic!("expected one refund: {command_results:?}"),
    };

    assert_eq!(refund_operation.payment_id(), Some(payment_operation.id()));
    assert!(matches!(
        restarted_services.handlers.complete_order_command_handler.handle(CompleteOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));

    assert_eq!(
        restarted_services.reconciler.reconcile_next_pending_billing_operation().await.expect(LOST_REFUND_REPLY_ERROR),
        BillingReconciliation::Rescheduled
    );

    wait_until_due().await;

    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(RECOVER_REFUND_ERROR),
        BillingReconciliation::Settled
    );

    assert!(matches!(
        restarted_services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));
    assert!(matches!(
        restarted_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id: order.id() }).await,
        Err(OrdersError::Domain(OrderError::InvalidTransition))
    ));

    let (cancelled_order, _) = order_services
        .handlers
        .get_order_query_handler
        .handle(GetOrderQuery { order_id: order.id() })
        .await
        .expect(GET_CANCELLED_ORDER_ERROR);

    assert_eq!((cancelled_order.status(), cancelled_order.version().revision()), (OrderStatus::Cancelled, 6));

    let billing_operation_count = billing_client.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR).len();

    assert_eq!(billing_operation_count, 2);

    let active_orders = order_services
        .handlers
        .list_customer_orders_query_handler
        .handle(ListCustomerOrdersQuery {
            customer_id: create_order_command.customer_id,
            active_only: true,
            before: None,
            limit: Some(1),
        })
        .await
        .expect(LIST_ACTIVE_ORDERS_ERROR);

    assert!(active_orders.is_empty());

    assert_persisted_lifecycle(&orders_fixture.pool, &order).await;
}

async fn assert_persisted_lifecycle(db_pool: &pg_pool::DbPool, order: &Order) {
    let connection = db_pool.get_conn().await.expect(GET_CONNECTION_ERROR);

    let order_count: i64 = connection
        .query_one(COUNT_CUSTOMER_ORDERS_SQL, &[&order.customer_id().as_uuid()])
        .await
        .expect(COUNT_ORDERS_ERROR)
        .get(0);

    assert_eq!(order_count, 1);

    let outbox_events = connection.query(SELECT_ORDER_EVENTS_SQL, &[&order.id().as_uuid()]).await.expect(READ_OUTBOX_ERROR);

    assert_eq!(
        outbox_events.iter().map(|row| (row.get::<_, &str>(0), row.get::<_, &str>(1))).collect::<Vec<_>>(),
        [
            (CREATED_VERSION, CREATED_EVENT),
            (CONFIRMED_VERSION, CONFIRMED_EVENT),
            (PAYMENT_REQUESTED_VERSION, PAYMENT_REQUESTED_EVENT),
            (PAID_VERSION, PAID_EVENT),
            (REFUND_REQUESTED_VERSION, REFUND_REQUESTED_EVENT),
            (CANCELLED_VERSION, CANCELLED_EVENT),
        ]
    );

    let billing_operation_count: i64 = connection.query_one(COUNT_BILLING_OPERATIONS_SQL, &[&order.id().as_uuid()]).await.expect(COUNT_BILLING_ERROR).get(0);

    assert_eq!(billing_operation_count, 2);
}

#[tokio::test]
async fn http_commands_require_empty_bodies_and_return_billing_locations() {
    let orders_fixture = OrdersFixture::start().await;
    let order_services = orders_fixture.services();
    let create_order_command = new_create_order_command();

    let order = order_services
        .handlers
        .create_order_command_handler
        .handle(create_order_command.clone())
        .await
        .expect(CREATE_HTTP_ORDER_ERROR);

    let orders_router = orders_routes(order_services.handlers.clone(), None);

    let nonempty_body_response = post_order_action(&orders_router, order.id(), CONFIRM_ACTION, Body::from(EMPTY_JSON_OBJECT)).await;

    assert_eq!(nonempty_body_response.status(), StatusCode::BAD_REQUEST);

    let unknown_action_response = post_order_action(&orders_router, order.id(), UNSUPPORTED_ACTION, Body::empty()).await;

    assert_eq!(unknown_action_response.status(), StatusCode::NOT_FOUND);

    let confirmation_response = post_order_action(&orders_router, order.id(), CONFIRM_ACTION, Body::empty()).await;

    assert_eq!(confirmation_response.status(), StatusCode::OK);

    let confirmed_order: serde_json::Value = read_json(confirmation_response).await;

    assert_eq!(confirmed_order["status"], "confirmed");
    assert_eq!(confirmed_order["total"], "3453.84");

    let payment_response = post_order_action(&orders_router, order.id(), PAY_ACTION, Body::empty()).await;

    let http_payment_id = assert_billing_response(payment_response, order.id(), BillingKind::Payment).await;

    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(SUBMIT_HTTP_PAYMENT_ERROR),
        BillingReconciliation::Rescheduled
    );

    wait_until_due().await;

    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(SETTLE_HTTP_PAYMENT_ERROR),
        BillingReconciliation::Settled
    );

    let completion_response = post_order_action(&orders_router, order.id(), COMPLETE_ACTION, Body::empty()).await;

    assert_eq!(completion_response.status(), StatusCode::OK);

    let completed_order: serde_json::Value = read_json(completion_response).await;

    assert_eq!(completed_order["status"], "completed");
    assert_eq!(completed_order["total"], "3453.84");
    assert_eq!(
        order_services
            .handlers
            .get_billing_operation_query_handler
            .handle(GetBillingOperationQuery {
                order_id: order.id(),
                billing_operation_id: http_payment_id
            })
            .await
            .expect(HTTP_PAYMENT_ERROR)
            .status(),
        BillingStatus::Succeeded
    );

    let unpaid_order = order_services
        .handlers
        .create_order_command_handler
        .handle(new_create_order_command())
        .await
        .expect(CREATE_HTTP_CANCELLATION_ERROR);

    let cancellation_response = post_order_action(&orders_router, unpaid_order.id(), CANCEL_ACTION, Body::empty()).await;

    assert_eq!(cancellation_response.status(), StatusCode::OK);

    let cancelled_order: serde_json::Value = read_json(cancellation_response).await;

    assert_eq!(cancelled_order["status"], "cancelled");
    assert_eq!(cancelled_order["total"], "3453.84");
}

#[tokio::test]
async fn competing_commands_observe_serialized_order_transitions() {
    let orders_fixture = OrdersFixture::start().await;
    let order_services = orders_fixture.services();
    let restarted_services = orders_fixture.services();
    let create_order_command = new_create_order_command();

    let order_to_cancel = order_services
        .handlers
        .create_order_command_handler
        .handle(create_order_command.clone())
        .await
        .expect(CREATE_CANCELLATION_ORDER_ERROR);

    let (confirmation_result, cancellation_result) = tokio::join!(
        order_services.handlers.confirm_order_command_handler.handle(ConfirmOrderCommand {
            order_id: order_to_cancel.id()
        }),
        restarted_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand {
            order_id: order_to_cancel.id()
        }),
    );

    assert!(matches!(cancellation_result, Ok(CancelOrderResult::Cancelled(order)) if order.status() == OrderStatus::Cancelled));

    assert!(confirmation_result.is_ok() || matches!(confirmation_result, Err(OrdersError::Domain(OrderError::InvalidTransition))));

    let order_to_complete = order_services
        .handlers
        .create_order_command_handler
        .handle(new_create_order_command())
        .await
        .expect(CREATE_COMPLETION_ORDER_ERROR);

    order_services
        .handlers
        .confirm_order_command_handler
        .handle(ConfirmOrderCommand {
            order_id: order_to_complete.id(),
        })
        .await
        .expect(CONFIRM_ORDER_ERROR);

    order_services
        .handlers
        .pay_order_command_handler
        .handle(PayOrderCommand {
            order_id: order_to_complete.id(),
        })
        .await
        .expect(PAY_ORDER_ERROR);

    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(SUBMIT_PAYMENT_ERROR),
        BillingReconciliation::Rescheduled
    );

    wait_until_due().await;

    assert_eq!(
        order_services.reconciler.reconcile_next_pending_billing_operation().await.expect(SETTLE_PAYMENT_ERROR),
        BillingReconciliation::Settled
    );

    let (completion_result, refund_result) = tokio::join!(
        order_services.handlers.complete_order_command_handler.handle(CompleteOrderCommand {
            order_id: order_to_complete.id()
        }),
        restarted_services.handlers.cancel_order_command_handler.handle(CancelOrderCommand {
            order_id: order_to_complete.id()
        }),
    );

    let (order_after_race, _) = order_services
        .handlers
        .get_order_query_handler
        .handle(GetOrderQuery {
            order_id: order_to_complete.id(),
        })
        .await
        .expect(READ_AFTER_RACE_ERROR);
    match (completion_result, refund_result) {
        (Ok(_), Err(OrdersError::Domain(OrderError::InvalidTransition))) => assert_eq!(order_after_race.status(), OrderStatus::Completed),
        (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(CancelOrderResult::RefundRequested(_))) => {
            assert_eq!(order_after_race.status(), OrderStatus::RefundPending)
        }
        (completion_result, refund_result) => panic!("unexpected results: {completion_result:?}, {refund_result:?}"),
    }
}

#[tokio::test]
async fn failed_outbox_insert_rolls_back_order() {
    let orders_fixture = OrdersFixture::start().await;
    let order_services = orders_fixture.services();
    let create_order_command = new_create_order_command();

    let connection = orders_fixture.pool.get_conn().await.expect(GET_CONNECTION_ERROR);

    connection.batch_execute(REJECT_CREATED_EVENT_SQL).await.expect(REJECT_OUTBOX_ERROR);

    let creation = order_services.handlers.create_order_command_handler.handle(create_order_command.clone()).await;

    assert!(matches!(creation, Err(OrdersError::Internal(_))));

    let orders_after_failure = order_services
        .handlers
        .list_customer_orders_query_handler
        .handle(ListCustomerOrdersQuery {
            customer_id: create_order_command.customer_id,
            active_only: false,
            before: None,
            limit: None,
        })
        .await
        .expect(READ_AFTER_ROLLBACK_ERROR);

    assert!(orders_after_failure.is_empty());

    let delivery_count: i64 = connection.query_scalar("SELECT count(*) FROM order_delivery_details", &[]).await.unwrap();

    assert_eq!(delivery_count, 0);

    connection.batch_execute(ALLOW_CREATED_EVENT_SQL).await.expect(RESTORE_OUTBOX_ERROR);

    order_services
        .handlers
        .create_order_command_handler
        .handle(create_order_command)
        .await
        .expect(CREATE_AFTER_ROLLBACK_ERROR);
}

async fn wait_until_due() {
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
}

async fn post_order_action(orders_router: &axum::Router, order_id: OrderId, order_action: &str, request_body: Body) -> Response {
    let http_request = Request::post(format!("/api/v1/orders/{order_id}/{order_action}"));

    orders_router
        .clone()
        .oneshot(http_request.body(request_body).expect(BUILD_REQUEST_ERROR))
        .await
        .expect(SEND_REQUEST_ERROR)
}

async fn assert_billing_response(http_response: Response, order_id: OrderId, billing_kind: BillingKind) -> BillingOperationId {
    assert_eq!(http_response.status(), StatusCode::ACCEPTED);

    let operation_location = http_response
        .headers()
        .get(header::LOCATION)
        .expect(MISSING_BILLING_LOCATION)
        .to_str()
        .expect(INVALID_BILLING_LOCATION)
        .to_owned();

    let operation: serde_json::Value = read_json(http_response).await;
    let operation_id: BillingOperationId = serde_json::from_value(operation["id"].clone()).expect(DECODE_RESPONSE_ERROR);

    assert_eq!(operation_location, format!("/api/v1/orders/{order_id}/operations/{operation_id}"));

    assert_eq!(operation["kind"], json!(billing_kind));
    assert_eq!(operation["amount"], "3453.84");

    operation_id
}

async fn read_json<T: serde::de::DeserializeOwned>(http_response: Response) -> T {
    let response_body = to_bytes(http_response.into_body(), 64 * 1024).await.expect(READ_BODY_ERROR);

    serde_json::from_slice(&response_body).expect(DECODE_RESPONSE_ERROR)
}

#[transaction_context]
#[tokio::test]
async fn stale_worker_cannot_reschedule_a_reclaimed_operation() {
    let orders_fixture = OrdersFixture::start().await;
    let order_services = orders_fixture.services();

    let payment_operation = request_payment(&order_services).await;

    let billing_repository = BillingPgRepository::new(orders_fixture.pool.clone());
    let stale_lock_id = Uuid::now_v7();
    let current_lock_id = Uuid::now_v7();

    let tx = orders_fixture.pool.start_transaction().await.unwrap();

    billing_repository
        .claim_next_pending_billing_operation(stale_lock_id, 0)
        .await
        .expect(CLAIM_ERROR)
        .expect(MISSING_PENDING_PAYMENT);

    tx.commit().await.unwrap();

    let tx = orders_fixture.pool.start_transaction().await.unwrap();

    billing_repository
        .claim_next_pending_billing_operation(current_lock_id, 1000)
        .await
        .expect(RECLAIM_ERROR)
        .expect(MISSING_EXPIRED_PAYMENT);

    tx.commit().await.unwrap();

    let tx = orders_fixture.pool.start_transaction().await.unwrap();

    let rescheduled = billing_repository
        .reschedule_billing_operation_by_id_and_lock_id(payment_operation.id(), stale_lock_id, 1)
        .await
        .expect(STALE_UPDATE_ERROR);

    let settled = billing_repository
        .finish_billing_operation_by_id_and_lock_id(payment_operation.id(), stale_lock_id, BillingStatus::Declined)
        .await
        .expect(STALE_UPDATE_ERROR);

    tx.rollback().await.unwrap();

    assert!(!rescheduled);
    assert!(!settled);

    let tx = orders_fixture.pool.start_transaction().await.unwrap();

    let current_rescheduled = billing_repository
        .reschedule_billing_operation_by_id_and_lock_id(payment_operation.id(), current_lock_id, 1)
        .await
        .expect(CURRENT_UPDATE_ERROR);

    tx.commit().await.unwrap();

    assert!(current_rescheduled);
}

#[tokio::test]
async fn invalid_order_is_paused_and_database_errors_release_the_claim() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();
    let conn = fixture.pool.get_conn().await.expect(GET_CONNECTION_ERROR);

    let first = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.expect(FIRST_ORDER_ERROR);

    services
        .handlers
        .confirm_order_command_handler
        .handle(ConfirmOrderCommand { order_id: first.id() })
        .await
        .expect(CONFIRM_FIRST_ORDER_ERROR);

    let first_payment = services
        .handlers
        .pay_order_command_handler
        .handle(PayOrderCommand { order_id: first.id() })
        .await
        .expect(FIRST_PAYMENT_ERROR);

    let second = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.expect(SECOND_ORDER_ERROR);

    services
        .handlers
        .confirm_order_command_handler
        .handle(ConfirmOrderCommand { order_id: second.id() })
        .await
        .expect(CONFIRM_SECOND_ORDER_ERROR);

    let second_payment = services
        .handlers
        .pay_order_command_handler
        .handle(PayOrderCommand { order_id: second.id() })
        .await
        .expect(SECOND_PAYMENT_ERROR);

    conn.execute(CORRUPT_ORDER_TOTAL_SQL, &[&first.id().as_uuid()]).await.expect(CORRUPT_TOTAL_ERROR);

    let first_attempt = services.reconciler.reconcile_next_pending_billing_operation().await;

    assert!(matches!(first_attempt, Err(OrdersError::InvalidStoredOrder(_))));
    assert!(fixture.billing.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR).is_empty());

    let paused: bool = conn.query_one(CHECK_PAUSED_SQL, &[&first_payment.id().as_uuid()]).await.expect(CHECK_PAUSED_ERROR).get(0);
    assert!(paused);

    // Make the order lookup fail after the second payment has been claimed.
    conn.batch_execute(HIDE_ORDERS_TABLE_SQL).await.expect(SIMULATE_DATABASE_FAILURE_ERROR);

    let failed_lookup = services.reconciler.reconcile_next_pending_billing_operation().await;

    assert!(matches!(failed_lookup, Err(OrdersError::Internal(_))));
    assert!(fixture.billing.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR).is_empty());

    conn.batch_execute(RESTORE_ORDERS_TABLE_SQL).await.expect(RESTORE_ORDERS_ERROR);

    let recovered = services.reconciler.reconcile_next_pending_billing_operation().await.expect(PROCESS_SECOND_PAYMENT_ERROR);

    assert_eq!(recovered, BillingReconciliation::Rescheduled);
    assert!(fixture.billing.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR).contains_key(&second_payment.id()));
}

#[tokio::test]
async fn conflicting_catalog_prices_leave_orders_and_outbox_empty() {
    use orders_service::orders::client::{CatalogHttpClient, service_http_client};

    let fixture = OrdersFixture::start().await;

    let request = new_create_order_command();
    let product_id = request.items[0].product_id;
    let offer = |price| {
        json!({
            (ID_FIELD): product_id,
            (SKU_FIELD): PRODUCT_SKU,
            "title": LAPTOP_NAME,
            "description": "Laptop",
            "brand": "Apple",
            "model": "Pro",
            "category": "Laptops",
            "image_urls": ["http://example.test/1"],
            "attributes": {},
            "list_price": 200,
            (PRICE_FIELD): price,
            (CURRENCY_FIELD): USD_CURRENCY,
            (AVAILABLE_FIELD): true
        })
    };
    let offers = json!([offer(100), offer(200)]);

    let catalog = axum::Router::new().route(CATALOG_PATH, axum::routing::post(async move || axum::Json(offers)));

    let listener = tokio::net::TcpListener::bind(EPHEMERAL_ADDRESS).await.expect(CATALOG_LISTENER_ERROR);
    let endpoint = format!("http://{}/", listener.local_addr().expect(CATALOG_ADDRESS_ERROR)).parse().expect(CATALOG_URL_ERROR);

    let server = tokio::spawn(async move { axum::serve(listener, catalog).await });

    let settings = app_config().orders;
    let http_client = service_http_client(settings.catalog.timeout_ms.get()).expect(HTTP_CLIENT_ERROR);
    let catalog_client = CatalogHttpClient::new(http_client, &endpoint).expect(CATALOG_CLIENT_ERROR);

    let services = OrderServices::new(
        fixture.pool.clone(),
        Arc::new(OutboxPgRepository::new(fixture.pool.clone())),
        Arc::new(catalog_client),
        fixture.billing.clone(),
        &settings,
    )
    .expect(BUILD_ORDER_SERVICES_ERROR);

    // A premature checkout would report an internal error instead of the input or Catalog error.
    let conn = fixture.pool.get_conn().await.expect(GET_CONNECTION_ERROR);

    fixture.pool.close();

    let mut invalid_request = request.clone();
    invalid_request.items.clear();

    let validation = services.handlers.create_order_command_handler.handle(invalid_request).await;

    assert!(matches!(validation, Err(OrdersError::Invalid(_))));

    let creation = services.handlers.create_order_command_handler.handle(request).await;

    server.abort();

    let Err(OrdersError::Dependency {
        service: CATALOG_SERVICE,
        cause,
    }) = creation
    else {
        panic!("{}", EXPECTED_DUPLICATE_PRODUCT);
    };
    assert!(cause.to_string().contains(DUPLICATE_PRODUCT_MESSAGE));

    let counts = conn.query_one(COUNT_ORDERS_AND_EVENTS_SQL, &[]).await.expect(ROW_COUNTS_ERROR);

    assert_eq!(counts.get::<_, i64>(0), 0);
    assert_eq!(counts.get::<_, i64>(1), 0);
}

#[tokio::test]
async fn inconsistent_payment_amount_is_paused_before_provider_call() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();
    let order = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.expect(CREATE_ORDER_ERROR);

    services
        .handlers
        .confirm_order_command_handler
        .handle(ConfirmOrderCommand { order_id: order.id() })
        .await
        .expect(CONFIRM_ORDER_ERROR);
    let payment = services
        .handlers
        .pay_order_command_handler
        .handle(PayOrderCommand { order_id: order.id() })
        .await
        .expect(REQUEST_PAYMENT_ERROR);

    let conn = fixture.pool.get_conn().await.expect(GET_CONNECTION_ERROR);
    conn.execute(CORRUPT_BILLING_AMOUNT_SQL, &[&payment.id().as_uuid()]).await.expect(SIMULATE_MISMATCH_ERROR);

    let reconciliation = services.reconciler.reconcile_next_pending_billing_operation().await;

    assert!(matches!(reconciliation, Err(OrdersError::Domain(OrderError::InvalidSnapshot))));
    assert!(fixture.billing.operations.lock().expect(LOCK_BILLING_OPERATIONS_ERROR).is_empty());
    assert_eq!(
        services.reconciler.reconcile_next_pending_billing_operation().await.expect(PAUSED_ERROR),
        BillingReconciliation::Idle
    );
}

#[tokio::test]
async fn creation_and_payment_each_commit_their_writes_in_one_transaction() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();
    let executor = fixture.pool.executor();

    let order = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.unwrap();
    let order_id = order.id();

    let creation_is_atomic = executor.exists(CREATION_IS_ATOMIC_SQL, &[&order_id.as_uuid()]).await.unwrap();

    assert!(creation_is_atomic);

    services.handlers.confirm_order_command_handler.handle(ConfirmOrderCommand { order_id }).await.unwrap();

    let payment = services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id }).await.unwrap();

    let payment_is_atomic = executor.exists(PAYMENT_IS_ATOMIC_SQL, &[&payment.id().as_uuid()]).await.unwrap();

    assert!(payment_is_atomic);
}

#[tokio::test]
async fn order_locks_and_writes_reject_autocommit() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let orders = OrdersPgRepository::new(fixture.pool.clone());
    let billing = BillingPgRepository::new(fixture.pool.clone());

    let order = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.unwrap();

    let lock_error = orders.get_order_by_id_for_update(order.id()).await.unwrap_err();

    let update_error = orders.update_order_status_by_id(&order).await.unwrap_err();

    let claim_error = billing.claim_next_pending_billing_operation(Uuid::now_v7(), 1).await.unwrap_err();

    for error in [lock_error, update_error, claim_error] {
        assert!(matches!(error, OrdersError::Internal(cause) if matches!(cause.downcast_ref::<DbError>(), Some(DbError::TransactionRequired))));
    }
}

#[tokio::test]
async fn concurrent_payment_and_cancellation_persist_only_the_winning_transition() {
    let fixture = OrdersFixture::start().await;
    let handlers = fixture.services().handlers;

    let order = handlers.create_order_command_handler.handle(new_create_order_command()).await.unwrap();
    let order_id = order.id();

    handlers.confirm_order_command_handler.handle(ConfirmOrderCommand { order_id }).await.unwrap();

    let (payment, cancellation) = tokio::join!(
        handlers.pay_order_command_handler.handle(PayOrderCommand { order_id }),
        handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id }),
    );

    let (stored_order, _) = handlers.get_order_query_handler.handle(GetOrderQuery { order_id }).await.unwrap();

    let payments: i64 = fixture.pool.executor().query_scalar(COUNT_BILLING_OPERATIONS_SQL, &[&order_id.as_uuid()]).await.unwrap();

    let events = fixture.pool.executor().query(SELECT_ORDER_EVENTS_SQL, &[&order_id.as_uuid()]).await.unwrap();

    assert_eq!(stored_order.version().revision(), 3);
    assert_eq!(events.len(), 3);

    let last_event: &str = events[2].get(1);

    match (payment, cancellation) {
        (Ok(_), Err(OrdersError::Domain(OrderError::InvalidTransition))) => {
            assert_eq!(stored_order.status(), OrderStatus::PaymentPending);
            assert_eq!(payments, 1);
            assert_eq!(last_event, PAYMENT_REQUESTED_EVENT);
        }
        (Err(OrdersError::Domain(OrderError::InvalidTransition)), Ok(CancelOrderResult::Cancelled(_))) => {
            assert_eq!(stored_order.status(), OrderStatus::Cancelled);
            assert_eq!(payments, 0);
            assert_eq!(last_event, CANCELLED_EVENT);
        }
        outcomes => panic!("unexpected command outcomes: {outcomes:?}"),
    }
}

#[tokio::test]
async fn failed_refund_insert_rolls_back_order_and_outbox() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let payment = request_payment(&services).await;
    let order_id = payment.order_id();

    let submitted = services.reconciler.reconcile_next_pending_billing_operation().await.unwrap();
    assert_eq!(submitted, BillingReconciliation::Rescheduled);

    wait_until_due().await;

    let settled = services.reconciler.reconcile_next_pending_billing_operation().await.unwrap();
    assert_eq!(settled, BillingReconciliation::Settled);

    let executor = fixture.pool.executor();

    executor
        .execute("ALTER TABLE billing_operations ADD CONSTRAINT reject_refund CHECK (kind <> 'refund')", &[])
        .await
        .unwrap();

    let cancellation = services.handlers.cancel_order_command_handler.handle(CancelOrderCommand { order_id }).await;

    assert!(matches!(cancellation, Err(OrdersError::Internal(_))));

    let (stored_order, _) = services.handlers.get_order_query_handler.handle(GetOrderQuery { order_id }).await.unwrap();

    let events = executor.query(SELECT_ORDER_EVENTS_SQL, &[&order_id.as_uuid()]).await.unwrap();

    let operations: i64 = executor.query_scalar(COUNT_BILLING_OPERATIONS_SQL, &[&order_id.as_uuid()]).await.unwrap();

    assert_eq!(stored_order.status(), OrderStatus::Paid);
    assert_eq!(stored_order.version().revision(), 4);
    assert_eq!(events.len(), 4);
    assert_eq!(events[3].get::<_, &str>(1), PAID_EVENT);
    assert_eq!(operations, 1);
}

#[tokio::test]
async fn empty_billing_polls_reuse_the_connection() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let original_pid: i32 = fixture.pool.executor().query_scalar("SELECT pg_backend_pid()", &[]).await.unwrap();

    for _ in 0..3 {
        let outcome = services.reconciler.reconcile_next_pending_billing_operation().await.unwrap();

        assert_eq!(outcome, BillingReconciliation::Idle);
        assert_eq!(fixture.pool.pool_status().available, 1);
    }

    let final_pid: i32 = fixture.pool.executor().query_scalar("SELECT pg_backend_pid()", &[]).await.unwrap();

    assert_eq!(original_pid, final_pid);
}

async fn request_payment(services: &OrderServices) -> BillingOperation {
    let order = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.unwrap();
    let order_id = order.id();

    services.handlers.confirm_order_command_handler.handle(ConfirmOrderCommand { order_id }).await.unwrap();

    services.handlers.pay_order_command_handler.handle(PayOrderCommand { order_id }).await.unwrap()
}

#[tokio::test]
async fn invalid_billing_revision_is_paused_before_returning_the_mapping_error() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let payment = request_payment(&services).await;

    fixture
        .pool
        .executor()
        .execute("UPDATE billing_operations SET order_version = 0 WHERE id = $1", &[&payment.id().as_uuid()])
        .await
        .unwrap();

    let reconciliation = services.reconciler.reconcile_next_pending_billing_operation().await;

    assert!(matches!(reconciliation, Err(OrdersError::InvalidStoredBillingOperation { operation_id, .. }) if operation_id == payment.id()));
    assert!(fixture.billing.operations.lock().unwrap().is_empty());
    assert!(fixture.pool.executor().exists(CHECK_PAUSED_SQL, &[&payment.id().as_uuid()]).await.unwrap());
}

struct BillingWithConcurrentOrderChange {
    pool: Arc<pg_pool::DbPool>,
}

#[async_trait]
impl BillingClient for BillingWithConcurrentOrderChange {
    async fn get_operation_status(&self, _operation_id: BillingOperationId) -> Result<Option<BillingStatus>, OrdersError> {
        assert!(matches!(self.pool.transaction_executor(), Err(DbError::TransactionRequired)));

        Ok(None)
    }

    async fn submit_operation(&self, payment: &BillingOperation) -> Result<BillingStatus, OrdersError> {
        assert!(matches!(self.pool.transaction_executor(), Err(DbError::TransactionRequired)));

        // Simulate a change between the committed claim and the final provider response.
        self.pool
            .executor()
            .execute("UPDATE orders SET version = version + 1 WHERE id = $1", &[&payment.order_id().as_uuid()])
            .await?;

        Ok(BillingStatus::Succeeded)
    }
}

#[tokio::test]
async fn stale_revision_preserves_provider_outcome_without_applying_it_to_the_order() {
    let fixture = OrdersFixture::start().await;

    let services = OrderServices::new(
        fixture.pool.clone(),
        Arc::new(OutboxPgRepository::new(fixture.pool.clone())),
        Arc::new(TestCatalog),
        Arc::new(BillingWithConcurrentOrderChange { pool: fixture.pool.clone() }),
        &app_config().orders,
    )
    .unwrap();

    let payment = request_payment(&services).await;
    let order_id = payment.order_id();

    let reconciliation = services.reconciler.reconcile_next_pending_billing_operation().await;

    assert!(matches!(reconciliation, Err(OrdersError::Domain(OrderError::StaleBillingOperation))));

    let stored_payment = services
        .handlers
        .get_billing_operation_query_handler
        .handle(GetBillingOperationQuery {
            order_id,
            billing_operation_id: payment.id(),
        })
        .await
        .unwrap();

    let (stored_order, _) = services.handlers.get_order_query_handler.handle(GetOrderQuery { order_id }).await.unwrap();

    let events = fixture.pool.executor().query(SELECT_ORDER_EVENTS_SQL, &[&order_id.as_uuid()]).await.unwrap();

    assert_eq!(stored_payment.status(), BillingStatus::Succeeded);
    assert_eq!(stored_order.status(), OrderStatus::PaymentPending);
    assert_eq!(stored_order.version().revision(), 4);
    assert_eq!(events.len(), 3);
}
