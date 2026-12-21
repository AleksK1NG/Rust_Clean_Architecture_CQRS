use super::{OrdersFixture, new_create_order_command, post_order_action, read_json, request_payment, wait_until_due};
use crate::fixtures::{SearchFixture, eventually};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::{Router, middleware};
use orders_service::infra::http_errors::error_envelope_middleware;
use orders_service::orders::api::http::orders_routes;
use orders_service::orders::ports::OrderProjectionRepository;
use orders_service::orders::usecase::{BillingReconciliation, SearchOrdersQuery, SearchOrdersQueryHandler};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

fn courier_request() -> Value {
    json!({
        "customer_id": Uuid::now_v7(),
        "sales_channel": "mobile",
        "fulfillment_method": "courier",
        "recipient": {"first_name": "Avery", "last_name": "Example", "email": "avery@example.test", "phone": "+14155550142"},
        "delivery_address": {
            "country_code": "US", "state": "CA", "city": "San Francisco", "postal_code": "94105",
            "address_line_1": "42 Example Lane", "address_line_2": "Unit 7", "delivery_instructions": "Ring the bell"
        },
        "items": [{"product_id": Uuid::now_v7(), "quantity": 2}]
    })
}

async fn get_json(router: &Router, path: &str, expected_status: StatusCode) -> Value {
    let request = Request::get(path).body(Body::empty()).unwrap();

    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), expected_status, "{path}");

    read_json(response).await
}

fn checkout_request(checkout: &Value) -> Request<Body> {
    Request::post("/api/v1/orders")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(checkout.to_string()))
        .unwrap()
}

#[tokio::test]
async fn only_order_details_include_private_delivery_fields() {
    let fixture = OrdersFixture::start().await;
    let router = orders_routes(fixture.services().handlers, None);
    let checkout = courier_request();

    let response = router.clone().oneshot(checkout_request(&checkout)).await.unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);

    let location = response.headers()[header::LOCATION].to_str().unwrap().to_owned();
    let created: Value = read_json(response).await;

    assert_eq!(location, format!("/api/v1/orders/{}", created["id"].as_str().unwrap()));
    assert_eq!(created["total"], "3468.84");
    assert_eq!(created["tax"], "255.84");
    assert_eq!(created["shipping"], "15.00");
    assert_eq!(created["items"][0]["unit_price"], "1599.00");
    assert_eq!(created["items"][0]["product_id"], checkout["items"][0]["product_id"]);
    assert_eq!(created["sales_channel"], "mobile");
    assert_eq!(created["fulfillment_method"], "courier");
    assert!(created.get("recipient").is_none());
    assert!(created.get("delivery_address").is_none());

    let details = get_json(&router, &location, StatusCode::OK).await;

    assert_eq!(details["id"], created["id"]);
    assert_eq!(details["recipient"], checkout["recipient"]);
    assert_eq!(details["delivery_address"], checkout["delivery_address"]);

    let customer_id = checkout["customer_id"].as_str().unwrap();
    let list_path = format!("/api/v1/orders?customer_id={customer_id}&active_only=true&limit=1");

    let orders = get_json(&router, &list_path, StatusCode::OK).await;

    assert_eq!(orders.as_array().unwrap().len(), 1);
    assert_eq!(orders[0]["id"], created["id"]);
    assert_eq!(orders[0]["items"], created["items"]);
    assert!(orders[0].get("recipient").is_none());
    assert!(orders[0].get("delivery_address").is_none());
}

#[tokio::test]
async fn invalid_checkout_returns_a_public_error_and_creates_no_order() {
    let fixture = OrdersFixture::start().await;
    let router = orders_routes(fixture.services().handlers, None).layer(middleware::from_fn(error_envelope_middleware));
    let checkout = courier_request();

    for (field, invalid_field) in [
        ("/recipient/email", json!("missing-domain")),
        ("/delivery_address/country_code", json!("us")),
        ("/delivery_address", Value::Null),
        ("/items/0/quantity", json!(0)),
    ] {
        let mut invalid_checkout = checkout.clone();
        *invalid_checkout.pointer_mut(field).unwrap() = invalid_field;

        let response = router.clone().oneshot(checkout_request(&invalid_checkout)).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{field}");

        let error: Value = read_json(response).await;

        assert_eq!(error["error"]["code"], "validation_error");
        assert_eq!(error["path"], "/api/v1/orders");
    }

    let customer_id = checkout["customer_id"].as_str().unwrap();

    let orders = get_json(&router, &format!("/api/v1/orders?customer_id={customer_id}"), StatusCode::OK).await;

    assert_eq!(orders, json!([]));
}

#[tokio::test]
async fn malformed_input_identifies_the_failing_http_extractor() {
    let fixture = OrdersFixture::start().await;
    let router = orders_routes(fixture.services().handlers, None).layer(middleware::from_fn(error_envelope_middleware));

    let mut checkout = courier_request();
    checkout["items"][0]["unit_price"] = json!("0.01");

    let response = router.clone().oneshot(checkout_request(&checkout)).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let error: Value = read_json(response).await;

    assert_eq!(error["error"]["code"], "invalid_json");

    let invalid_path = get_json(&router, "/api/v1/orders/invalid-id", StatusCode::BAD_REQUEST).await;
    let invalid_query = get_json(&router, "/api/v1/orders?customer_id=invalid-id", StatusCode::BAD_REQUEST).await;

    assert_eq!(invalid_path["error"]["code"], "invalid_path");
    assert_eq!(invalid_query["error"]["code"], "invalid_query");
}

#[tokio::test]
async fn operation_lookup_checks_both_ids_and_duplicate_payment_returns_conflict() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let payment = request_payment(&services).await;

    let router = orders_routes(services.handlers, None).layer(middleware::from_fn(error_envelope_middleware));
    let path = format!("/api/v1/orders/{}/operations/{}", payment.order_id(), payment.id());

    let operation = get_json(&router, &path, StatusCode::OK).await;

    assert_eq!(operation["id"], json!(payment.id()));
    assert_eq!(operation["kind"], "payment");
    assert_eq!(operation["status"], "pending");
    assert_eq!(operation["amount"], "3453.84");

    let unrelated_path = format!("/api/v1/orders/{}/operations/{}", Uuid::now_v7(), payment.id());

    let missing = get_json(&router, &unrelated_path, StatusCode::NOT_FOUND).await;

    assert_eq!(missing["error"]["code"], "not_found");

    let duplicate = post_order_action(&router, payment.order_id(), "pay", Body::empty()).await;

    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let conflict: Value = read_json(duplicate).await;

    assert_eq!(conflict["error"]["code"], "invalid_transition");
}

#[tokio::test]
async fn cancelling_a_paid_order_returns_a_refund_linked_to_the_original_charge() {
    let fixture = OrdersFixture::start().await;
    let services = fixture.services();

    let payment = request_payment(&services).await;

    let router = orders_routes(services.handlers, None);

    // The provider records the charge but loses its first response.
    let submission = services.reconciler.reconcile_next_pending_billing_operation().await.unwrap();
    assert_eq!(submission, BillingReconciliation::Rescheduled);

    wait_until_due().await;

    let recovery = services.reconciler.reconcile_next_pending_billing_operation().await.unwrap();
    assert_eq!(recovery, BillingReconciliation::Settled);

    let response = post_order_action(&router, payment.order_id(), "cancel", Body::empty()).await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let location = response.headers()[header::LOCATION].to_str().unwrap().to_owned();
    let refund: Value = read_json(response).await;

    assert_eq!(refund["kind"], "refund");
    assert_eq!(refund["payment_id"], json!(payment.id()));
    assert_ne!(refund["id"], refund["payment_id"]);
    assert_eq!(refund["amount"], "3453.84");

    let stored_refund = get_json(&router, &location, StatusCode::OK).await;

    assert_eq!(stored_refund, refund);
}

#[tokio::test]
async fn search_routes_return_the_same_orders_and_reject_mixed_pagination() {
    let (fixture, search_fixture) = tokio::join!(OrdersFixture::start(), SearchFixture::start());

    let services = fixture.services();
    let repository = Arc::new(search_fixture.create_index().await);
    let search = Arc::new(SearchOrdersQueryHandler::new(repository.clone(), 100));
    let router = orders_routes(services.handlers.clone(), Some(search.clone())).layer(middleware::from_fn(error_envelope_middleware));

    for _ in 0..2 {
        let order = services.handlers.create_order_command_handler.handle(new_create_order_command()).await.unwrap();

        repository.index_order(&order.into()).await.unwrap();
    }

    eventually("both orders are searchable", || async {
        search.page(SearchOrdersQuery::default()).await.is_ok_and(|(_, _, total)| total == 2)
    })
    .await;

    let filters = "query=MacBook&status=created&brand=Apple&min_unit_price=1599.00&max_quantity=2&limit=1";
    let first_path = format!("/api/v1/orders/search?{filters}");

    let first = get_json(&router, &first_path, StatusCode::OK).await;

    assert_eq!(first["orders"][0]["items"][0]["unit_price"], "1599.00");
    assert!(first["orders"][0].get("recipient").is_none());
    assert!(first.get("total").is_none());

    let cursor = first["next_cursor"].as_str().unwrap();

    let second = get_json(&router, &format!("{first_path}&cursor={cursor}"), StatusCode::OK).await;
    let numbered = get_json(&router, &format!("/api/v1/orders/search/page?{filters}&page=2"), StatusCode::OK).await;

    assert_ne!(first["orders"][0]["id"], second["orders"][0]["id"]);
    assert!(second["next_cursor"].is_null());
    assert_eq!(numbered["orders"], second["orders"]);
    assert_eq!(numbered["page"], 2);
    assert_eq!(numbered["total"], 2);

    for invalid_query in [
        "search?page=1",
        "search/page?cursor=abc",
        "search?min_quantity=0",
        "search?min_total=1.001",
        "search?sku=%20",
    ] {
        let path = format!("/api/v1/orders/{invalid_query}");

        let error = get_json(&router, &path, StatusCode::BAD_REQUEST).await;

        assert_eq!(error["error"]["code"], "validation_error");
    }
}
