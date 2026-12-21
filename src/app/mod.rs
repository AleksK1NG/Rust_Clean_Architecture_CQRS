//! Compose and run the Orders service.

mod constants;
mod dependencies;
pub mod http;
mod http_server;
mod shutdown;

use self::constants::{BILLING_WORKER_NAME, HTTP_SERVER_ERROR, NO_ACTIVE_WORKERS_ERROR, ORDER_CONSUMER_NAME, OUTBOX_CLEANUP_NAME, OUTBOX_PUBLISHER_NAME};
use crate::config::AppConfig;
pub use dependencies::OrderServices;
use dependencies::{Infrastructure, build_search};
use shutdown::wait_for_shutdown_signal;

use std::sync::Arc;
use std::time::Duration;

use service_telemetry::probes::KubernetesProbes;
use sqlx::migrate::Migrator;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use self::http::{ProbesState, build_router};
use crate::infra::kafka::{create_kafka_producer, create_kafka_topics_if_not_exist};
use crate::infra::metrics::MetricsState;
use crate::orders::api::kafka::OrdersEventsConsumer;
use crate::orders::worker::BillingWorker;
use crate::outbox::publisher::kafka_outbox_publisher::KafkaOutboxPublisher;
use crate::outbox::relay::OutboxRelay;
use crate::outbox::repository::outbox_pg_repository::OutboxPgRepository;
use crate::outbox::repository_traits::OutboxRepository;

/// Order migrations embedded at compile time.
pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations/orders");

/// Owns process configuration, cancellation signals and background tasks.
pub struct App {
    app_config: AppConfig,
    /// Stop accepting connections and signal workers to exit.
    shutdown: CancellationToken,
    /// Cancels requests not completed with `graceful_shutdown_timeout`.
    requests_cancel: CancellationToken,
    /// Background tasks for the entire life of the service.
    background_tasks: JoinSet<anyhow::Result<&'static str>>,
}

impl App {
    /// Database connections open in [`Self::run`].
    pub fn new(app_config: AppConfig) -> Self {
        Self {
            app_config,
            shutdown: CancellationToken::new(),
            requests_cancel: CancellationToken::new(),
            background_tasks: JoinSet::new(),
        }
    }

    /// Start the service and drain in-flight requests on shutdown.
    ///
    /// # Errors
    /// Returns startup errors and unexpected exits of critical background tasks.
    pub async fn run(mut self) -> anyhow::Result<()> {
        let app_config = &self.app_config;

        let Infrastructure {
            registry: metrics_registry,
            http_metrics,
            db_pool,
        } = Infrastructure::initialize(app_config).await?;

        let outbox_repository: Arc<dyn OutboxRepository> = Arc::new(OutboxPgRepository::new(db_pool.clone()));

        let order_services = OrderServices::with_http_clients(db_pool.clone(), outbox_repository.clone(), &app_config.orders)?;

        let billing_worker = BillingWorker::new(
            order_services.reconciler.clone(),
            Duration::from_millis(app_config.orders.billing_poll_ms.get()),
            &metrics_registry,
        )?;

        create_kafka_topics_if_not_exist(&app_config.kafka).await?;

        let kafka_producer = create_kafka_producer(&app_config.kafka)?;

        let outbox_relay = Arc::new(OutboxRelay::new(
            Arc::clone(&db_pool),
            outbox_repository,
            Arc::new(KafkaOutboxPublisher::new(kafka_producer.clone(), &app_config.kafka)),
            app_config.outbox.clone(),
        ));

        let (search_orders_query_handler, orders_events_consumers) = build_search(app_config, &kafka_producer).await?;

        let metrics_state = MetricsState { registry: metrics_registry };

        let probes = Arc::new(KubernetesProbes::default());

        let http_router = build_router(
            order_services.handlers,
            search_orders_query_handler,
            ProbesState::new(Arc::clone(&probes), db_pool, Duration::from_millis(app_config.db.readiness_timeout_ms.get())),
            http_metrics,
            metrics_state,
            app_config.http.clone(),
            self.requests_cancel.clone(),
        );

        let http_server = self.start_http_server(http_router).await?;

        self.start_background_tasks(outbox_relay, orders_events_consumers, billing_worker);

        probes.set_live(true);
        probes.set_ready(true);

        tracing::info!(http_addr = %self.app_config.http.addr, "service started");

        let service_result = self.wait_for_shutdown().await;

        self.shutdown_subsystems(http_server, &probes, &kafka_producer).await;

        service_result
    }

    async fn wait_for_shutdown(&mut self) -> anyhow::Result<()> {
        tokio::select! {
            biased;

            worker_exit = self.background_tasks.join_next() => {
                match worker_exit {
                    Some(Ok(Ok(worker_name))) => anyhow::bail!("{worker_name} stopped unexpectedly"),
                    Some(Ok(Err(worker_error))) => Err(worker_error),
                    Some(Err(join_error)) => Err(join_error.into()),
                    None => anyhow::bail!(NO_ACTIVE_WORKERS_ERROR),
                }
            }
            () = self.shutdown.cancelled() => anyhow::bail!(HTTP_SERVER_ERROR),
            () = wait_for_shutdown_signal() => {
                tracing::info!("shutdown signal received");
                Ok(())
            }
        }
    }

    fn start_background_tasks(
        &mut self,
        outbox_relay: Arc<OutboxRelay>,
        orders_events_consumers: Option<[OrdersEventsConsumer; 2]>,
        billing_worker: BillingWorker,
    ) {
        let publishing_shutdown_token = self.shutdown.clone();
        let publishing_relay = Arc::clone(&outbox_relay);

        self.background_tasks.spawn(async move {
            publishing_relay.run_publishing(publishing_shutdown_token).await;

            Ok(OUTBOX_PUBLISHER_NAME)
        });

        let cleanup_shutdown_token = self.shutdown.clone();

        self.background_tasks.spawn(async move {
            outbox_relay.run_cleanup(cleanup_shutdown_token).await;

            Ok(OUTBOX_CLEANUP_NAME)
        });

        if let Some(order_event_consumers) = orders_events_consumers {
            for order_event_consumer in order_event_consumers {
                let consumer_shutdown = self.shutdown.clone();

                self.background_tasks.spawn(async move {
                    order_event_consumer.run(consumer_shutdown).await?;

                    Ok(ORDER_CONSUMER_NAME)
                });
            }
        }

        let billing_shutdown = self.shutdown.clone();

        self.background_tasks.spawn(async move {
            billing_worker.run(billing_shutdown).await;

            Ok(BILLING_WORKER_NAME)
        });
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app_workers.rs"]
mod worker_tests;
