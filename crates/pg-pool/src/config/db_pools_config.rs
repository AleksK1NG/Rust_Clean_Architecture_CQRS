//! Configuration of recording and reading pools.

use serde::Deserialize;

use crate::config::PostgresConfig;

/// Pools [`crate::DbPools`]: writing in primary, reading from a replica.
#[derive(Debug, Clone, Deserialize)]
pub struct DbPoolsConfig {
    pub write: PostgresConfig,
    pub read: PostgresConfig,
}
