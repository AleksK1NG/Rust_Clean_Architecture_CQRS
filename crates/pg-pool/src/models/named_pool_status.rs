//! Pool status with its metric mark.

use deadpool_postgres::Status;

/// Pool status and `pool` tag value.
#[derive(Debug, Clone)]
pub struct NamedPoolStatus {
    pub pool_name: String,
    pub status: Status,
}
