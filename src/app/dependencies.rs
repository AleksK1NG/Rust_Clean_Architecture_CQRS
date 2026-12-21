use super::MIGRATOR;
use super::constants::{
    CREATE_SEARCH_INDEX_ERROR, REGISTER_BUILD_METRIC_ERROR, REGISTER_HTTP_METRICS_ERROR, REGISTER_POOL_METRICS_ERROR, REGISTER_PROCESS_METRICS_ERROR,
    REGISTER_RUNTIME_METRICS_ERROR,
};
use crate::config::AppConfig;
use crate::infra::constants::{BUILD_INFO_METRIC, METRIC_PREFIX, SERVICE_NAME};
use crate::infra::kafka::KafkaProducer;
use crate::orders::api::http::OrderHandlers;
use crate::orders::api::kafka::OrdersEventsConsumer;
use crate::orders::client::{BillingHttpClient, CatalogHttpClient, service_endpoint, service_http_client};
use crate::orders::ports::{BillingClient, CatalogClient};
use crate::orders::repository::OrdersElasticsearchRepository;
use crate::orders::repository::{BillingPgRepository, OrdersPgRepository};
use crate::orders::settings::OrdersSettings;
use crate::orders::usecase::{
    BillingReconciler, CancelOrderCommandHandler, CompleteOrderCommandHandler, ConfirmOrderCommandHandler, CreateOrderCommandHandler,
    GetBillingOperationQueryHandler, GetOrderQueryHandler, ListCustomerOrdersQueryHandler, PayOrderCommandHandler, SearchOrdersQueryHandler,
};
use crate::outbox::repository_traits::OutboxRepository;
use anyhow::Context;
use pg_pool::{DbPool, DbPoolCollector};
use prometheus::Registry;
use service_telemetry::http_metrics::HttpMetrics;
use service_telemetry::metrics::{self, TokioRuntimeCollector};

use std::sync::Arc;

/// Shares adapters across commands, queries and background reconciliation.
pub struct OrderServices {
    pub handlers: OrderHandlers,
    pub reconciler: Arc<BillingReconciler>,
}

impl OrderServices {
    /// Build the Catalog and Billing clients once and share them for the lifetime of the service.
    pub(super) fn with_http_clients(
        db_pool: Arc<DbPool>,
        outbox_repository: Arc<dyn OutboxRepository>,
        orders_settings: &OrdersSettings,
    ) -> anyhow::Result<Self> {
        let catalog_client = Arc::new(CatalogHttpClient::new(
            service_http_client(orders_settings.catalog.timeout_ms.get())?,
            &service_endpoint(&orders_settings.catalog.endpoint)?,
        )?);

        let billing_client = Arc::new(BillingHttpClient::new(
            service_http_client(orders_settings.billing.timeout_ms.get())?,
            &service_endpoint(&orders_settings.billing.endpoint)?,
        )?);

        Self::new(db_pool, outbox_repository, catalog_client, billing_client, orders_settings)
    }

    /// Wire each order handler to its required adapters and keep the billing client in the reconciler.
    pub fn new(
        db_pool: Arc<DbPool>,
        outbox_repository: Arc<dyn OutboxRepository>,
        catalog_client: Arc<dyn CatalogClient>,
        billing_client: Arc<dyn BillingClient>,
        orders_settings: &OrdersSettings,
    ) -> anyhow::Result<Self> {
        let orders_repository = Arc::new(OrdersPgRepository::new(db_pool.clone()));
        let billing_repository = Arc::new(BillingPgRepository::new(db_pool.clone()));

        let handlers = OrderHandlers {
            create_order_command_handler: Arc::new(CreateOrderCommandHandler {
                db_pool: db_pool.clone(),
                orders_repository: orders_repository.clone(),
                catalog_client,
                outbox_repository: outbox_repository.clone(),
                max_items: orders_settings.max_items,
                max_quantity: orders_settings.max_quantity,
                tax_rate_bps: orders_settings.tax_rate_bps.try_into()?,
                courier_shipping: orders_settings.courier_shipping.try_into()?,
            }),
            confirm_order_command_handler: Arc::new(ConfirmOrderCommandHandler {
                db_pool: db_pool.clone(),
                orders_repository: orders_repository.clone(),
                outbox_repository: outbox_repository.clone(),
            }),
            pay_order_command_handler: Arc::new(PayOrderCommandHandler {
                db_pool: db_pool.clone(),
                orders_repository: orders_repository.clone(),
                billing_repository: billing_repository.clone(),
                outbox_repository: outbox_repository.clone(),
            }),
            cancel_order_command_handler: Arc::new(CancelOrderCommandHandler {
                db_pool: db_pool.clone(),
                orders_repository: orders_repository.clone(),
                billing_repository: billing_repository.clone(),
                outbox_repository: outbox_repository.clone(),
            }),
            complete_order_command_handler: Arc::new(CompleteOrderCommandHandler {
                db_pool: db_pool.clone(),
                orders_repository: orders_repository.clone(),
                outbox_repository: outbox_repository.clone(),
            }),
            get_order_query_handler: Arc::new(GetOrderQueryHandler {
                orders_repository: orders_repository.clone(),
            }),
            list_customer_orders_query_handler: Arc::new(ListCustomerOrdersQueryHandler {
                orders_repository: orders_repository.clone(),
                max_list_limit: orders_settings.max_list_limit,
            }),
            get_billing_operation_query_handler: Arc::new(GetBillingOperationQueryHandler {
                billing_repository: billing_repository.clone(),
            }),
        };

        let billing_reconciler = BillingReconciler {
            db_pool,
            orders_repository,
            billing_repository,
            outbox_repository,
            billing_client,
            lock_ms: orders_settings.billing_lock_ms.get().try_into()?,
            retry_ms: orders_settings.billing_retry_ms.get().try_into()?,
        };

        Ok(Self {
            handlers,
            reconciler: Arc::new(billing_reconciler),
        })
    }
}

pub(super) struct Infrastructure {
    pub registry: Arc<Registry>,
    pub http_metrics: Arc<HttpMetrics>,
    pub db_pool: Arc<DbPool>,
}

impl Infrastructure {
    /// Register service metrics, apply migrations and connect the shared PostgreSQL pool.
    pub async fn initialize(app_config: &AppConfig) -> anyhow::Result<Self> {
        let metrics_registry = Arc::new(Registry::new());

        metrics::register_build_info(&metrics_registry, BUILD_INFO_METRIC, env!("CARGO_PKG_VERSION")).context(REGISTER_BUILD_METRIC_ERROR)?;
        metrics::register_process_metrics(&metrics_registry).context(REGISTER_PROCESS_METRICS_ERROR)?;
        TokioRuntimeCollector::register(&metrics_registry).context(REGISTER_RUNTIME_METRICS_ERROR)?;

        let http_metrics = Arc::new(HttpMetrics::new(&metrics_registry, METRIC_PREFIX).context(REGISTER_HTTP_METRICS_ERROR)?);

        pg_pool::run_migrations(&app_config.db.migrations, &MIGRATOR, SERVICE_NAME).await?;

        let db_pool = Arc::new(DbPool::connect(&app_config.db.connection, SERVICE_NAME).await?);

        DbPoolCollector::register(&metrics_registry, METRIC_PREFIX, Arc::clone(&db_pool) as _).context(REGISTER_POOL_METRICS_ERROR)?;

        Ok(Self {
            registry: metrics_registry,
            http_metrics,
            db_pool,
        })
    }
}

/// Both adapters share the same index and are enabled together.
pub(super) async fn build_search(
    app_config: &AppConfig,
    kafka_producer: &KafkaProducer,
) -> anyhow::Result<(Option<Arc<SearchOrdersQueryHandler>>, Option<[OrdersEventsConsumer; 2]>)> {
    if !app_config.elasticsearch.enabled {
        return Ok((None, None));
    }

    let search_repository = OrdersElasticsearchRepository::new(&app_config.elasticsearch)?;

    search_repository.ensure_index().await.context(CREATE_SEARCH_INDEX_ERROR)?;

    let search_repository = Arc::new(search_repository);

    let search_orders_query_handler = SearchOrdersQueryHandler::new(search_repository.clone(), app_config.orders.max_list_limit.get());

    let order_event_consumers = OrdersEventsConsumer::pair(&app_config.kafka, kafka_producer, search_repository)?;

    Ok((Some(Arc::new(search_orders_query_handler)), Some(order_event_consumers)))
}
