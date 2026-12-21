//! Search projection retries, duplicate delivery and dead-letter routing.

use super::constants::{
    COMPLETE_ORDER_ERROR, COMPLETED_EVENT, CONFIRM_ORDER_ERROR, CONFIRMED_EVENT, CONFIRMED_SEARCH_CONDITION, CONSUMER_STOPPED_ERROR, CONSUMERS_ERROR,
    CREATED_AT_FIELD, CREATED_EVENT, CREATED_STATUS, CURRENCY_FIELD, CUSTOMER_ID_FIELD, DLQ_CONSUMER_ERROR, DLQ_ERROR, DLQ_GROUP, DUPLICATE_SNAPSHOT_CONDITION,
    EXPECTED_RETRY_COUNT, ID_FIELD, INDEXED_PRODUCT_NAME, INDEXING_FAILURE, INVALID_EVENT_KEY, ITEMS_FIELD, JOIN_CONSUMER_ERROR, MALFORMED_JSON,
    ORDER_AGGREGATE_TYPE, PRICE_FIELD, PRODUCER_ERROR, PRODUCT_ID_FIELD, PRODUCT_NAME, PRODUCT_SKU, PUBLISH_EVENT_ERROR, QUANTITY_FIELD,
    RECEIVE_EXHAUSTED_ERROR, RECEIVE_MALFORMED_ERROR, REQUEST_PAYMENT_ERROR, RESTORE_ORDER_ERROR, SEARCH_ERROR, SERIALIZE_ORDER_ERROR, SETTLE_ERROR, SKU_FIELD,
    STATUS_FIELD, TOTAL_FIELD, UPDATED_AT_FIELD, USD_CURRENCY, VERSION_FIELD,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use orders_service::infra::kafka::{
    AGGREGATE_TYPE_HEADER, EVENT_ID_HEADER, EVENT_TYPE_HEADER, KafkaProducer, RETRY_COUNT_HEADER, create_kafka_producer, create_manual_commit_consumer,
    find_kafka_header_by_key,
};
use orders_service::orders::api::kafka::OrdersEventsConsumer;
use orders_service::orders::domain::{BillingOperation, BillingStatus, Order, OrderSearchProjection, OrderStatus};
use orders_service::orders::ports::{OrderProjectionRepository, OrderSearchRepository};
use orders_service::orders::repository::OrdersElasticsearchRepository;
use orders_service::orders::usecase::OrdersError;
use orders_service::orders::usecase::SearchOrdersQuery;
use rdkafka::message::{Header, Message, OwnedHeaders};
use rdkafka::producer::FutureRecord;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::fixtures::{KafkaFixture, SearchFixture, eventually};

struct SearchWithFailures {
    repository: OrdersElasticsearchRepository,
    attempts: AtomicUsize,
}

#[async_trait]
impl OrderProjectionRepository for SearchWithFailures {
    async fn index_order(&self, order_search_projection: &OrderSearchProjection) -> Result<(), OrdersError> {
        // Fail the first confirmation attempt and every completion to exercise retry and dead-letter routing.
        if order_search_projection.order().status() == OrderStatus::Completed
            || (order_search_projection.order().status() == OrderStatus::Confirmed && self.attempts.fetch_add(1, Ordering::Relaxed) == 0)
        {
            return Err(OrdersError::internal(anyhow::anyhow!(INDEXING_FAILURE)));
        }

        self.repository.index_order(order_search_projection).await
    }
}

#[async_trait]
impl OrderSearchRepository for SearchWithFailures {
    async fn search_orders(&self, search_filter: &SearchOrdersQuery, search_limit: u32) -> Result<orders_service::orders::usecase::SearchResults, OrdersError> {
        self.repository.search_orders(search_filter, search_limit).await
    }
}

#[tokio::test]
async fn kafka_projection_retries_routes_failed_events_and_keeps_newest_search_projection() {
    let (kafka_fixture, elasticsearch_fixture) = tokio::join!(KafkaFixture::start(), SearchFixture::start());
    let kafka_config = kafka_fixture.topics().await;
    let kafka_producer = create_kafka_producer(&kafka_config).expect(PRODUCER_ERROR);

    let search_repository = Arc::new(SearchWithFailures {
        repository: elasticsearch_fixture.create_index().await,
        attempts: AtomicUsize::new(0),
    });

    let order_event_consumers = OrdersEventsConsumer::pair(&kafka_config, &kafka_producer, search_repository.clone()).expect(CONSUMERS_ERROR);
    let dead_letter_consumer = create_manual_commit_consumer(&kafka_config, DLQ_GROUP, &kafka_config.dlq_topic).expect(DLQ_CONSUMER_ERROR);

    let shutdown_token = CancellationToken::new();
    let mut consumer_tasks = JoinSet::new();
    for order_event_consumer in order_event_consumers {
        consumer_tasks.spawn(order_event_consumer.run(shutdown_token.clone()));
    }

    let mut order = demo_order();
    let original_order = order.clone();

    order.confirm().expect(CONFIRM_ORDER_ERROR);

    send_order(&kafka_producer, &kafka_config.topic, &order, CONFIRMED_EVENT).await;

    let confirmed_orders_filter = SearchOrdersQuery {
        query: Some(PRODUCT_NAME.to_owned()),
        status: Some(OrderStatus::Confirmed),
        from: None,
        to: None,
        limit: Some(5),
        ..Default::default()
    };
    eventually(CONFIRMED_SEARCH_CONDITION, || async {
        search_repository
            .search_orders(&confirmed_orders_filter, 5)
            .await
            .is_ok_and(|search_results| search_results.orders.len() == 1 && search_results.orders[0].order().version().revision() == 2)
    })
    .await;

    assert_eq!(search_repository.attempts.load(Ordering::Relaxed), 2);

    let mut filters = SearchOrdersQuery {
        query: Some("Portable".into()),
        sku: Some(PRODUCT_SKU.to_owned().try_into().unwrap()),
        brand: Some("Apple".into()),
        category: Some("Laptops".into()),
        ..Default::default()
    };

    let matches = search_repository.search_orders(&filters, 5).await.expect(SEARCH_ERROR);

    assert_eq!(matches.orders[0].order().items().len(), 2);

    filters.max_unit_price = Some(100.try_into().unwrap());

    assert!(search_repository.search_orders(&filters, 5).await.expect(SEARCH_ERROR).orders.is_empty());

    send_order(&kafka_producer, &kafka_config.topic, &original_order, CREATED_EVENT).await;
    search_repository.repository.index_order(&original_order.into()).await.expect(DUPLICATE_SNAPSHOT_CONDITION);

    assert_eq!(
        search_repository.search_orders(&confirmed_orders_filter, 5).await.expect(SEARCH_ERROR).orders.len(),
        1
    );

    send(&kafka_producer, &kafka_config.topic, INVALID_EVENT_KEY, CREATED_EVENT, MALFORMED_JSON).await;
    let malformed_message = tokio::time::timeout(Duration::from_secs(20), dead_letter_consumer.recv())
        .await
        .expect(RECEIVE_MALFORMED_ERROR)
        .expect(DLQ_ERROR);

    assert_eq!(malformed_message.payload(), Some(MALFORMED_JSON));

    // Missing confirmation time invalidates an otherwise well-formed event.
    let mut invalid_snapshot = serde_json::to_value(&order).unwrap();
    invalid_snapshot["confirmed_at"] = serde_json::Value::Null;
    let invalid_payload = serde_json::to_vec(&invalid_snapshot).unwrap();

    send(&kafka_producer, &kafka_config.topic, &order.id().to_string(), CONFIRMED_EVENT, &invalid_payload).await;

    let rejected_snapshot = tokio::time::timeout(Duration::from_secs(20), dead_letter_consumer.recv()).await.unwrap().unwrap();
    assert_eq!(rejected_snapshot.payload(), Some(invalid_payload.as_slice()));

    order.request_payment().expect(REQUEST_PAYMENT_ERROR);
    let payment_operation = BillingOperation::payment(&order);
    order.settle_billing(&payment_operation, BillingStatus::Succeeded).expect(SETTLE_ERROR);
    order.complete().expect(COMPLETE_ORDER_ERROR);

    send_order(&kafka_producer, &kafka_config.topic, &order, COMPLETED_EVENT).await;
    let exhausted_message = tokio::time::timeout(Duration::from_secs(20), dead_letter_consumer.recv())
        .await
        .expect(RECEIVE_EXHAUSTED_ERROR)
        .expect(DLQ_ERROR);

    assert_eq!(exhausted_message.key(), Some(order.id().to_string().as_bytes()));
    assert_eq!(
        find_kafka_header_by_key(&exhausted_message, RETRY_COUNT_HEADER).as_deref(),
        Some(EXPECTED_RETRY_COUNT)
    );

    shutdown_token.cancel();
    while let Some(consumer_task_result) = consumer_tasks.join_next().await {
        consumer_task_result.expect(JOIN_CONSUMER_ERROR).expect(CONSUMER_STOPPED_ERROR);
    }
}

fn demo_order() -> Order {
    let created_at = Utc::now();
    let id = Uuid::now_v7();

    serde_json::from_value(serde_json::json!({
        (ID_FIELD): id,
        "order_number": format!("ORD-{}", id.simple().to_string().to_uppercase()),
        "sales_channel": "web",
        "fulfillment_method": "pickup",
        "tax_rate_bps": 0,
        "shipping": 0,
        "items_count": 2,
        "total_quantity": 3,
        "subtotal": 160100,
        "discount": 0,
        "tax": 0,
        (CUSTOMER_ID_FIELD): Uuid::now_v7(),
        (STATUS_FIELD): CREATED_STATUS,
        (VERSION_FIELD): 1,
        (CURRENCY_FIELD): USD_CURRENCY,
        (TOTAL_FIELD): 160_100,
        (ITEMS_FIELD): [{
            "id": Uuid::now_v7(),
            (PRODUCT_ID_FIELD): Uuid::now_v7(),
            (SKU_FIELD): PRODUCT_SKU,
            "title": INDEXED_PRODUCT_NAME,
            "description": "Portable workstation",
            "brand": "Apple",
            "model": "Pro",
            "category": "Laptops",
            "image_urls": ["http://example.test/1"],
            "attributes": {"color": "Black"},
            "list_price": 159900,
            "subtotal": 159900,
            "total": 159900,
            "discount": 0,
            "tax": 0,
            (PRICE_FIELD): 159_900,
            (QUANTITY_FIELD): 1
        }, {
            "id": Uuid::now_v7(),
            "product_id": Uuid::now_v7(),
            "title": "Earbuds",
            "description": "Wireless headphones",
            "sku": "EAR",
            "brand": "Sony",
            "category": "Audio",
            "model": "Buds",
            "image_urls": ["http://example.test/2"],
            "attributes": {},
            "quantity": 2,
            "unit_price": 100,
            "list_price": 100,
            "subtotal": 200,
            "discount": 0,
            "tax": 0,
            "total": 200
        }],
        (CREATED_AT_FIELD): created_at,
        (UPDATED_AT_FIELD): created_at,
    }))
    .expect(RESTORE_ORDER_ERROR)
}

async fn send_order(kafka_producer: &KafkaProducer, kafka_topic: &str, order: &Order, order_event_type: &str) {
    send(
        kafka_producer,
        kafka_topic,
        &order.id().to_string(),
        order_event_type,
        &serde_json::to_vec(order).expect(SERIALIZE_ORDER_ERROR),
    )
    .await;
}

async fn send(kafka_producer: &KafkaProducer, kafka_topic: &str, message_key: &str, order_event_type: &str, message_payload: &[u8]) {
    let event_id = Uuid::now_v7().to_string();
    let kafka_headers = OwnedHeaders::new()
        .insert(Header {
            key: AGGREGATE_TYPE_HEADER,
            value: Some(ORDER_AGGREGATE_TYPE),
        })
        .insert(Header {
            key: EVENT_ID_HEADER,
            value: Some(event_id.as_str()),
        })
        .insert(Header {
            key: EVENT_TYPE_HEADER,
            value: Some(order_event_type),
        });

    kafka_producer
        .send(
            FutureRecord::to(kafka_topic).key(message_key).payload(message_payload).headers(kafka_headers),
            Duration::from_secs(5),
        )
        .await
        .expect(PUBLISH_EVENT_ERROR);
}

#[tokio::test]
async fn cursor_and_numbered_pages_break_date_ties_by_order_id() {
    use orders_service::orders::usecase::SearchOrdersQueryHandler;

    let fixture = SearchFixture::start().await;
    let repository = Arc::new(fixture.create_index().await);
    let handler = SearchOrdersQueryHandler::new(repository.clone(), 100);
    let timestamp = Utc::now();
    let mut ids = Vec::new();

    for revision_index in 0..3 {
        let mut snapshot = serde_json::to_value(demo_order()).unwrap();
        snapshot[CREATED_AT_FIELD] = serde_json::json!(timestamp);
        snapshot[UPDATED_AT_FIELD] = serde_json::json!(timestamp + chrono::Duration::seconds(3 - revision_index));

        let order: Order = serde_json::from_value(snapshot).unwrap();
        ids.push(order.id());

        repository.index_order(&order.into()).await.unwrap();
    }

    let mut by_creation = ids.clone();
    by_creation.sort();
    ids.reverse();

    eventually("all three orders are searchable", || async {
        handler.page(SearchOrdersQuery::default()).await.is_ok_and(|(_, _, total)| total == 3)
    })
    .await;

    for (field, direction, expected_ids) in [("created_at", "desc", by_creation), ("updated_at", "asc", ids)] {
        let filters = || SearchOrdersQuery {
            limit: Some(2),
            sort_by: Some(field.into()),
            sort_order: Some(direction.into()),
            ..Default::default()
        };

        let (first, cursor) = handler.cursor(filters()).await.unwrap();
        assert!(cursor.is_some());

        let (last, end) = handler.cursor(SearchOrdersQuery { cursor, ..filters() }).await.unwrap();
        let (numbered, page, total) = handler.page(SearchOrdersQuery { page: Some(2), ..filters() }).await.unwrap();

        assert_eq!((page, total), (2, 3));
        assert_eq!(numbered[0].order().id(), expected_ids[2]);
        assert!(end.is_none());
        assert_eq!(
            first.iter().chain(&last).map(|order_projection| order_projection.order().id()).collect::<Vec<_>>(),
            expected_ids
        );
    }
}
