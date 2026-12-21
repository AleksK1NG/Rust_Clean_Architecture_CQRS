//! Prometheus metrics tokio runtime: only stable `RuntimeMetrics` (without `--cfg tokio_unstable`) are readable when scraped.

use std::sync::{Mutex, PoisonError};

use prometheus::{
    CounterVec, IntCounterVec, IntGauge, Opts, Registry,
    core::{Collector, Desc},
    proto::MetricFamily,
};
use tokio::runtime::{Handle, RuntimeMetrics};

/// How many metrics does [`TokioRuntimeCollector`] give.
const METRICS_COUNT: usize = 6;

/// Removes `RuntimeMetrics` on each `collect`: there is no background problem, the values are current at the time of scraping.
///
/// Tokio counters are monotonous with runtime, so the prometheus counters add a difference with the previous scratch.
pub struct TokioRuntimeCollector {
    runtime_metrics: RuntimeMetrics,
    workers: IntGauge,
    alive_tasks: IntGauge,
    global_queue_depth: IntGauge,
    worker_busy_seconds_total: CounterVec,
    worker_park_total: IntCounterVec,
    worker_park_unpark_total: IntCounterVec,
    descs: Vec<Desc>,
    /// Serializes `collect`: otherwise, two parallel scratches will add one delta twice.
    collect_lock: Mutex<()>,
}

impl TokioRuntimeCollector {
    /// Collector for the runtime on which it is called.
    ///
    /// # Errors
    ///
    /// Called out of tokio runtime, incorrect names or labeled metrics.
    pub fn for_current_runtime() -> prometheus::Result<Self> {
        let runtime_handle = Handle::try_current().map_err(|runtime_error| prometheus::Error::Msg(format!("tokio runtime metrics: {runtime_error}")))?;

        let workers = IntGauge::new("tokio_workers", "Number of tokio runtime worker threads.")?;
        let alive_tasks = IntGauge::new("tokio_alive_tasks", "Number of alive tasks in the tokio runtime.")?;
        let global_queue_depth = IntGauge::new("tokio_global_queue_depth", "Number of tasks in the tokio runtime global queue.")?;

        let worker_busy_seconds_total = CounterVec::new(
            Opts::new("tokio_worker_busy_seconds_total", "Total time the tokio worker has been busy polling tasks."),
            &["worker"],
        )?;
        let worker_park_total = IntCounterVec::new(
            Opts::new("tokio_worker_park_total", "Total number of times the tokio worker parked."),
            &["worker"],
        )?;
        let worker_park_unpark_total = IntCounterVec::new(
            Opts::new("tokio_worker_park_unpark_total", "Total number of times the tokio worker parked and unparked."),
            &["worker"],
        )?;

        let metric_descriptors: Vec<Desc> = [
            workers.desc(),
            alive_tasks.desc(),
            global_queue_depth.desc(),
            worker_busy_seconds_total.desc(),
            worker_park_total.desc(),
            worker_park_unpark_total.desc(),
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect();

        Ok(Self {
            runtime_metrics: runtime_handle.metrics(),
            workers,
            alive_tasks,
            global_queue_depth,
            worker_busy_seconds_total,
            worker_park_total,
            worker_park_unpark_total,
            descs: metric_descriptors,
            collect_lock: Mutex::new(()),
        })
    }

    /// Registers the current runtime collector in `metrics_registry`.
    ///
    /// # Errors
    ///
    /// Called out of tokio runtime or a metric with that name is already registered.
    pub fn register(metrics_registry: &Registry) -> prometheus::Result<()> {
        metrics_registry.register(Box::new(Self::for_current_runtime()?))
    }
}

impl Collector for TokioRuntimeCollector {
    fn desc(&self) -> Vec<&Desc> {
        self.descs.iter().collect()
    }

    fn collect(&self) -> Vec<MetricFamily> {
        // Under lock only reading tokio atoms and updating metrics, without I/O; poisoned lock does not interfere.
        let _collect_guard = self.collect_lock.lock().unwrap_or_else(PoisonError::into_inner);

        let worker_count = self.runtime_metrics.num_workers();

        self.workers.set(i64::try_from(worker_count).unwrap_or(i64::MAX));
        self.alive_tasks.set(i64::try_from(self.runtime_metrics.num_alive_tasks()).unwrap_or(i64::MAX));
        self.global_queue_depth
            .set(i64::try_from(self.runtime_metrics.global_queue_depth()).unwrap_or(i64::MAX));

        for worker_index in 0..worker_count {
            let worker_label = worker_index.to_string();

            let busy_seconds_counter = self.worker_busy_seconds_total.with_label_values(&[&worker_label]);
            let total_busy_seconds = self.runtime_metrics.worker_total_busy_duration(worker_index).as_secs_f64();
            busy_seconds_counter.inc_by((total_busy_seconds - busy_seconds_counter.get()).max(0.0));

            let park_counter = self.worker_park_total.with_label_values(&[&worker_label]);
            park_counter.inc_by(self.runtime_metrics.worker_park_count(worker_index).saturating_sub(park_counter.get()));

            let park_unpark_counter = self.worker_park_unpark_total.with_label_values(&[&worker_label]);
            park_unpark_counter.inc_by(
                self.runtime_metrics
                    .worker_park_unpark_count(worker_index)
                    .saturating_sub(park_unpark_counter.get()),
            );
        }

        let mut metric_families = Vec::with_capacity(METRICS_COUNT);
        metric_families.extend(self.workers.collect());
        metric_families.extend(self.alive_tasks.collect());
        metric_families.extend(self.global_queue_depth.collect());
        metric_families.extend(self.worker_busy_seconds_total.collect());
        metric_families.extend(self.worker_park_total.collect());
        metric_families.extend(self.worker_park_unpark_total.collect());

        metric_families
    }
}
