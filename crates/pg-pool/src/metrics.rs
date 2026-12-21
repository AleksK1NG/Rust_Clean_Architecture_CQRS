//! Prometheus-pool metrics: size, free connections, waiting for connection; read when scraping.

use std::sync::{Arc, Mutex, PoisonError};

use deadpool_postgres::Status;
use prometheus::{
    IntGaugeVec, Opts, Registry,
    core::{Collector, Desc},
    proto::MetricFamily,
};

use crate::db_pool::DbPool;
use crate::db_pools::DbPools;
use crate::models::NamedPoolStatus;
use crate::models::constants::{MAIN_POOL_NAME, POOL_LABEL, READ_POOL_NAME, WRITE_POOL_NAME};

/// How many metrics does [`DbPoolCollector`] give.
const METRICS_COUNT: usize = 4;

/// Pool state source for [`DbPoolCollector`].
pub trait PoolStatusSource: Send + Sync + 'static {
    /// Current status of all source pools.
    fn list_pool_statuses(&self) -> Vec<NamedPoolStatus>;
}

impl PoolStatusSource for DbPool {
    fn list_pool_statuses(&self) -> Vec<NamedPoolStatus> {
        vec![NamedPoolStatus {
            pool_name: MAIN_POOL_NAME.to_owned(),
            status: self.pool_status(),
        }]
    }
}

impl PoolStatusSource for DbPools {
    fn list_pool_statuses(&self) -> Vec<NamedPoolStatus> {
        vec![
            NamedPoolStatus {
                pool_name: WRITE_POOL_NAME.to_owned(),
                status: self.write_pool_status(),
            },
            NamedPoolStatus {
                pool_name: READ_POOL_NAME.to_owned(),
                status: self.read_pool_status(),
            },
        ]
    }
}

/// Removes the pool state on each `collect`.
pub struct DbPoolCollector {
    pool_status_source: Arc<dyn PoolStatusSource>,
    max_connections: IntGaugeVec,
    connections: IntGaugeVec,
    available_connections: IntGaugeVec,
    waiting: IntGaugeVec,
    descs: Vec<Desc>,
    /// Serializes `collect`: pool values are written and given in concert.
    collect_lock: Mutex<()>,
}

impl DbPoolCollector {
    /// Registers `{metric_prefix}_db_pool_*` metrics with the `pool` label in `metrics_registry`.
    ///
    /// # Errors
    ///
    /// The incorrect name of a metric or metric with such a name has already been registered.
    pub fn register(metrics_registry: &Registry, metric_prefix: &str, pool_status_source: Arc<dyn PoolStatusSource>) -> prometheus::Result<()> {
        let max_connections = build_pool_gauge(metric_prefix, "max_connections", "Maximum size of the database pool.")?;
        let connections = build_pool_gauge(metric_prefix, "connections", "Current number of connections in the database pool.")?;
        let available_connections = build_pool_gauge(metric_prefix, "available_connections", "Number of idle connections in the database pool.")?;
        let waiting = build_pool_gauge(metric_prefix, "waiting", "Number of callers waiting for a database connection.")?;

        let metric_descriptors: Vec<Desc> = [max_connections.desc(), connections.desc(), available_connections.desc(), waiting.desc()]
            .into_iter()
            .flatten()
            .cloned()
            .collect();

        metrics_registry.register(Box::new(Self {
            pool_status_source,
            max_connections,
            connections,
            available_connections,
            waiting,
            descs: metric_descriptors,
            collect_lock: Mutex::new(()),
        }))
    }

    /// Writes the state of one pool in metrics.
    fn set_pool_status(&self, pool_name: &str, pool_status: Status) {
        self.max_connections.with_label_values(&[pool_name]).set(to_gauge_value(pool_status.max_size));
        self.connections.with_label_values(&[pool_name]).set(to_gauge_value(pool_status.size));
        self.available_connections
            .with_label_values(&[pool_name])
            .set(to_gauge_value(pool_status.available));
        self.waiting.with_label_values(&[pool_name]).set(to_gauge_value(pool_status.waiting));
    }
}

impl Collector for DbPoolCollector {
    fn desc(&self) -> Vec<&Desc> {
        self.descs.iter().collect()
    }

    fn collect(&self) -> Vec<MetricFamily> {
        let _collect_guard = self.collect_lock.lock().unwrap_or_else(PoisonError::into_inner);

        for named_pool_status in self.pool_status_source.list_pool_statuses() {
            self.set_pool_status(&named_pool_status.pool_name, named_pool_status.status);
        }

        let mut metric_families = Vec::with_capacity(METRICS_COUNT);
        metric_families.extend(self.max_connections.collect());
        metric_families.extend(self.connections.collect());
        metric_families.extend(self.available_connections.collect());
        metric_families.extend(self.waiting.collect());

        metric_families
    }
}

/// Gauge `{metric_prefix}_db_pool_{metric_suffix}` with a pool tag.
fn build_pool_gauge(metric_prefix: &str, metric_suffix: &str, metric_help: &str) -> prometheus::Result<IntGaugeVec> {
    IntGaugeVec::new(Opts::new(format!("{metric_prefix}_db_pool_{metric_suffix}"), metric_help), &[POOL_LABEL])
}

/// `usize` pool to gauge value.
fn to_gauge_value(gauge_value: usize) -> i64 {
    i64::try_from(gauge_value).unwrap_or(i64::MAX)
}
