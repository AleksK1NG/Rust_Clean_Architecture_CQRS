//! Per-transaction settings. Time limits never change the next borrower's session.
use std::{future::Future, time::Duration};

use tokio::time::{Instant, timeout_at};
use tokio_postgres::{Client, IsolationLevel, types::Type};

use crate::{
    DbError,
    queries::{SET_LOCAL_LOCK_TIMEOUT_SQL, SET_LOCAL_STATEMENT_TIMEOUT_SQL},
};

/// Defaults to read-write with the server isolation level and pool statement timeout.
#[derive(Debug, Clone, Copy, Default)]
#[must_use]
pub struct TransactionOptions {
    pub(crate) isolation: Option<IsolationLevel>,
    pub(crate) read_only: bool,
    statement_timeout: Option<Duration>,
    lock_timeout: Option<Duration>,
    pub(crate) deadline: Option<Instant>,
}

impl TransactionOptions {
    /// Use the pool defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Override the default isolation level.
    pub fn isolation(mut self, isolation: IsolationLevel) -> Self {
        self.isolation = Some(isolation);

        self
    }

    /// Ask PostgreSQL to reject writes.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;

        self
    }

    /// Override the SQL statement limit. Zero disables it unless a deadline applies.
    pub fn statement_timeout(mut self, timeout: Duration) -> Self {
        self.statement_timeout = Some(timeout);

        self
    }

    /// Override the wait for each lock. Zero disables this separate limit.
    pub fn lock_timeout(mut self, timeout: Duration) -> Self {
        self.lock_timeout = Some(timeout);

        self
    }

    /// Limit acquisition, transaction setup and the managed body. Check again before commit.
    pub fn deadline(mut self, deadline: impl Into<Option<Instant>>) -> Self {
        self.deadline = deadline.into();

        self
    }

    /// Bind explicit types so the driver can send parse, bind and execute together.
    pub(crate) async fn apply(self, client: &Client, pool_timeout: Duration) -> Result<(), DbError> {
        let mut timeout = self.statement_timeout.unwrap_or(pool_timeout);

        if let Some(deadline) = self.deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(DbError::DeadlineExceeded);
            }

            timeout = if timeout.is_zero() { remaining } else { timeout.min(remaining) };
        }

        set_timeout(client, SET_LOCAL_STATEMENT_TIMEOUT_SQL, timeout).await?;

        if let Some(lock_timeout) = self.lock_timeout {
            set_timeout(client, SET_LOCAL_LOCK_TIMEOUT_SQL, lock_timeout).await?;
        }

        Ok(())
    }
}

/// A positive sub-millisecond timeout must never turn into PostgreSQL's unlimited zero.
async fn set_timeout(client: &Client, sql: &str, timeout: Duration) -> Result<(), DbError> {
    let milliseconds = if timeout.is_zero() { 0 } else { timeout.as_millis().max(1) };
    let timeout_parameter = i32::try_from(milliseconds).map_err(|_| DbError::InvalidTimeout)?.to_string();

    client.execute_typed(sql, &[(&timeout_parameter, Type::TEXT)]).await?;

    Ok(())
}

pub(crate) fn check_deadline(deadline: Option<Instant>) -> Result<(), DbError> {
    if deadline.is_some_and(|limit| limit <= Instant::now()) {
        return Err(DbError::DeadlineExceeded);
    }

    Ok(())
}

/// Never interrupt a commit already in flight with this timer.
pub(crate) async fn within<T, E: From<DbError>>(deadline: Option<Instant>, operation: impl Future<Output = Result<T, E>>) -> Result<T, E> {
    check_deadline(deadline)?;

    match deadline {
        Some(limit) => timeout_at(limit, operation).await.map_err(|_| DbError::DeadlineExceeded)?,
        None => operation.await,
    }
}
