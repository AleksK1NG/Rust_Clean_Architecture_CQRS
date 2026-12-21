//! SQL pools.

/// Expose `statement_timeout` only to the current transaction (similar to `SET LOCAL`, but with a parameter).
pub(crate) const SET_LOCAL_STATEMENT_TIMEOUT_SQL: &str = "SELECT set_config('statement_timeout', $1, true)";

pub(crate) const SET_LOCAL_LOCK_TIMEOUT_SQL: &str = "SELECT set_config('lock_timeout', $1, true)";

/// Check the liveness of the compound.
pub(crate) const PING_SQL: &str = "SELECT 1";

/// Checks both server recovery and the session's default transaction mode.
pub(crate) const CAN_WRITE_SQL: &str = "SELECT NOT pg_is_in_recovery() AND current_setting('transaction_read_only') = 'off'";
