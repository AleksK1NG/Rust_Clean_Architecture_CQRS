use super::App;
use crate::infra::kafka::{KafkaProducer, flush_kafka_producer};
use service_telemetry::probes::KubernetesProbes;
use std::time::Duration;
use tokio::task::JoinHandle;

const REQUESTS_CANCEL_GRACE: Duration = Duration::from_secs(5);

impl App {
    /// Stops the HTTP server and background tasks, then flushes the Kafka producer.
    pub(super) async fn shutdown_subsystems(&mut self, mut http_server: JoinHandle<()>, probes: &KubernetesProbes, kafka_producer: &KafkaProducer) {
        // Allow Kubernetes to remove this pod from endpoints before draining requests.
        probes.set_ready(false);

        let shutdown_drain_delay = self.app_config.service.shutdown_drain_delay();
        if !shutdown_drain_delay.is_zero() {
            tracing::info!(
                drain_delay_ms = shutdown_drain_delay.as_millis(),
                "waiting for kubernetes to remove pod from endpoints"
            );
            tokio::time::sleep(shutdown_drain_delay).await;
        }

        // Stop accepting requests and signal background tasks to exit.
        self.shutdown.cancel();

        let graceful_shutdown_timeout = self.app_config.service.graceful_shutdown_timeout();
        let http_server_result = match tokio::time::timeout(graceful_shutdown_timeout, &mut http_server).await {
            Ok(server_join_result) => Some(server_join_result),
            Err(_) => {
                // Cancel requests that outlive the graceful shutdown window.
                tracing::warn!(
                    timeout_ms = graceful_shutdown_timeout.as_millis(),
                    "http requests did not finish in time, cancelling them"
                );
                self.requests_cancel.cancel();
                tokio::time::timeout(REQUESTS_CANCEL_GRACE, &mut http_server).await.ok()
            }
        };

        match http_server_result {
            Some(Ok(())) => {}
            Some(Err(server_task_error)) => tracing::error!(error = %server_task_error, "http server task failed"),
            None => {
                tracing::error!("http server did not stop after cancelling requests, aborting it");
                http_server.abort();
            }
        }

        // Wait for workers to release their resources.
        let drain_workers = async {
            while let Some(worker_exit) = self.background_tasks.join_next().await {
                match worker_exit {
                    Ok(Ok(_)) => {}
                    Ok(Err(worker_error)) => tracing::error!(error = ?worker_error, "worker failed during shutdown"),
                    Err(join_error) => tracing::error!(error = %join_error, "worker task failed during shutdown"),
                }
            }
        };

        if tokio::time::timeout(graceful_shutdown_timeout, drain_workers).await.is_err() {
            tracing::warn!("background tasks did not stop within graceful shutdown timeout");
            self.background_tasks.shutdown().await;
        }

        // Flush buffered messages after the relay and consumers have stopped.
        if let Err(flush_error) = flush_kafka_producer(kafka_producer, self.app_config.kafka.flush_timeout()).await {
            tracing::error!(
                error = format!("{flush_error:#}"),
                "kafka producer flush failed, undelivered events will be republished"
            );
        }

        tracing::info!("service stopped");
    }
}

/// Waiting for SIGINT or SIGTERM (Kubernetes stops under SIGTERM).
pub(super) async fn wait_for_shutdown_signal() {
    let interrupt_signal = async {
        if let Err(signal_error) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %signal_error, "failed to install SIGINT handler");
            std::future::pending::<()>().await;
        }
    };

    let termination_signal = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut termination_stream) => {
                termination_stream.recv().await;
            }
            Err(signal_error) => {
                tracing::error!(error = %signal_error, "failed to install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };

    tokio::select! {
        () = interrupt_signal => {}
        () = termination_signal => {}
    }
}
