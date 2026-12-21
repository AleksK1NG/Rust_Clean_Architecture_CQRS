//! Background reconciliation of payment and refund operations.

use super::constants::{
    ERROR_OUTCOME, IDLE_OUTCOME, OUTCOME_LABEL, RECONCILIATION_HELP, RECONCILIATION_METRIC, RESCHEDULED_OUTCOME, SETTLED_OUTCOME, SUPERSEDED_OUTCOME,
};
use std::sync::Arc;
use std::time::Duration;

use prometheus::{IntCounterVec, Opts, Registry};
use tokio_util::sync::CancellationToken;

use crate::orders::usecase::{BillingReconciler, BillingReconciliation};

/// Schedules reconciliation and records the outcome of each attempt.
pub struct BillingWorker {
    reconciler: Arc<BillingReconciler>,
    interval: Duration,
    outcomes: IntCounterVec,
}

impl BillingWorker {
    /// Registers reconciliation outcomes once at startup.
    pub fn new(billing_reconciler: Arc<BillingReconciler>, poll_interval: Duration, metrics_registry: &Registry) -> anyhow::Result<Self> {
        let reconciliation_outcomes = IntCounterVec::new(Opts::new(RECONCILIATION_METRIC, RECONCILIATION_HELP), &[OUTCOME_LABEL])?;

        metrics_registry.register(Box::new(reconciliation_outcomes.clone()))?;

        Ok(Self {
            reconciler: billing_reconciler,
            interval: poll_interval,
            outcomes: reconciliation_outcomes,
        })
    }

    /// Drain pending operations and pause when idle or after an error.
    pub async fn run(self, shutdown_token: CancellationToken) {
        loop {
            let reconciliation_result = tokio::select! {
                biased;
                () = shutdown_token.cancelled() => return,
                reconciliation_result = self.reconciler.reconcile_next_pending_billing_operation() => reconciliation_result,
            };

            let (outcome_label, should_wait) = match reconciliation_result {
                Ok(BillingReconciliation::Idle) => (IDLE_OUTCOME, true),
                Ok(BillingReconciliation::Rescheduled) => (RESCHEDULED_OUTCOME, false),
                Ok(BillingReconciliation::Settled) => (SETTLED_OUTCOME, false),
                Ok(BillingReconciliation::Superseded) => (SUPERSEDED_OUTCOME, false),
                Err(error) => {
                    tracing::error!(error = ?error, "billing reconciliation failed");
                    (ERROR_OUTCOME, true)
                }
            };

            if outcome_label != IDLE_OUTCOME {
                self.outcomes.with_label_values(&[outcome_label]).inc();
            }

            if should_wait {
                tokio::select! {
                    biased;
                    () = shutdown_token.cancelled() => return,
                    () = tokio::time::sleep(self.interval) => {}
                }
            }
        }
    }
}
