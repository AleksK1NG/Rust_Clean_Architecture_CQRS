use crate::{AsyncContext, context::CURRENT, current};
use std::{error::Error, fmt, future::Future};
use tokio::{task::JoinHandle, time::Instant};

/// Installs `async_context` as the current context while `future` is polled; nested scopes restore the outer one on exit.
///
/// Use [`AsyncContext::run_with_timeout`] to also observe cancellation and the deadline.
pub async fn scope<F: Future>(async_context: AsyncContext, future: F) -> F::Output {
    CURRENT.scope(async_context, future).await
}

/// Spawns a Tokio task that runs in a snapshot of the current level, captured synchronously at the call site.
///
/// `set_*` inside the task do not reach the caller; the string-keyed map and the cancellation token are shared.
/// The caller's tracing span is not carried over:
/// add `.in_current_span()` at the call site when the task needs it.
/// Tokio's normal Send + 'static requirements apply. No automatic task lifetime.
///
/// # Panics
///
/// Outside a scope; use [`spawn_with`] to pass a context explicitly.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    spawn_with(current(), future)
}

/// Spawns a Tokio task that runs in a snapshot of `async_context` (a new level).
///
/// Use it for work whose context differs from the current one, for example a stream producer that outlives the
/// request and must not inherit its deadline or cancellation token.
pub fn spawn_with<F>(async_context: AsyncContext, future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::spawn(scope(async_context.snapshot(), future))
}

/// Like [`spawn`], for `!Send` futures inside a Tokio `LocalSet` (or a suitable local runtime).
///
/// # Panics
///
/// Outside a scope, or outside a `LocalSet`.
pub fn spawn_local<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + 'static,
    F::Output: 'static,
{
    let async_context = current().snapshot();
    tokio::task::spawn_local(scope(async_context, future))
}

/// Runs a blocking closure on the blocking pool with a snapshot of the current level installed.
///
/// A started blocking closure cannot be forcefully stopped by aborting its handle.
///
/// # Panics
///
/// Outside a scope.
pub fn spawn_blocking<F, R>(operation: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let async_context = current().snapshot();
    tokio::task::spawn_blocking(move || CURRENT.sync_scope(async_context, operation))
}

/// Why [`AsyncContext::run_with_timeout`] stopped a future before it completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StopReason {
    /// The cancellation token of the level was cancelled.
    Cancelled,
    /// The deadline of the level passed.
    DeadlineExceeded,
}
impl fmt::Display for StopReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Cancelled => "operation cancelled",
            Self::DeadlineExceeded => "context deadline exceeded",
        })
    }
}
impl Error for StopReason {}

impl AsyncContext {
    /// Installs this level while polling the operation. Without a deadline only cancellation applies.
    /// Changes to this level's deadline update the running timer.
    ///
    /// # Errors
    /// Returns [`StopReason::Cancelled`] on cancellation or [`StopReason::DeadlineExceeded`] on expiry.
    /// Expiry cancels this token and its descendants. Dropping the operation cannot undo external effects.
    pub async fn run_with_timeout<F: Future>(&self, operation: F) -> Result<F::Output, StopReason> {
        scope(self.clone(), self.drive(operation)).await
    }

    /// Runs on a child without an initial deadline. The parent can still cancel it.
    ///
    /// # Errors
    /// Returns [`StopReason`] on cancellation or expiry of a deadline set inside the operation.
    pub async fn run_without_timeout<F: Future>(&self, operation: F) -> Result<F::Output, StopReason> {
        self.child_without_timeout().run_with_timeout(operation).await
    }

    /// Runs in the same task with a fresh token and the inherited deadline.
    ///
    /// 1. Cancelling the parent token alone lets this operation continue if the caller keeps waiting.
    /// 2. If the caller drops the request future, it also drops this nested operation.
    /// 3. Use a separate task with its own context for work that must outlive the request.
    ///
    /// # Errors
    /// Returns [`StopReason`] on local cancellation or deadline expiry.
    pub async fn run_without_cancellation<F: Future>(&self, operation: F) -> Result<F::Output, StopReason> {
        self.child_without_cancellation().run_with_timeout(operation).await
    }

    /// Check cancellation first, then expiry. This inspection does not cancel the token.
    pub fn check(&self) -> Result<(), StopReason> {
        if self.is_cancelled() {
            return Err(StopReason::Cancelled);
        }

        if self.is_expired() {
            return Err(StopReason::DeadlineExceeded);
        }

        Ok(())
    }

    /// Wait for cancellation or a dynamically updated deadline, using the same timer as run_with_timeout.
    pub async fn done(&self) -> StopReason {
        match self.drive(std::future::pending::<std::convert::Infallible>()).await {
            Err(reason) => reason,
            Ok(never) => match never {},
        }
    }

    /// Poll the operation across timer changes without restarting it.
    async fn drive<F: Future>(&self, future: F) -> Result<F::Output, StopReason> {
        let cancellation_token = self.cancellation();
        let mut future = std::pin::pin!(future);

        loop {
            // Subscribe before reading the deadline, so a concurrent set_deadline is not missed.
            let mut deadline_changed_future = std::pin::pin!(self.deadline_changed().notified());
            deadline_changed_future.as_mut().enable();

            if cancellation_token.is_cancelled() {
                return Err(StopReason::Cancelled);
            }

            let deadline = self.deadline();
            if deadline.is_some_and(|deadline| deadline <= Instant::now()) {
                cancellation_token.cancel();

                return Err(StopReason::DeadlineExceeded);
            }

            let deadline_future = async move {
                match deadline {
                    Some(deadline_instant) => tokio::time::sleep_until(deadline_instant).await,
                    None => std::future::pending::<()>().await,
                }
            };

            tokio::select! {
                biased;

                () = cancellation_token.cancelled() => return Err(StopReason::Cancelled),
                () = deadline_future => continue,
                () = deadline_changed_future => continue,
                output = future.as_mut() => return Ok(output),
            }
        }
    }
}

/// Calls [`AsyncContext::run_with_timeout`] on the current level.
///
/// # Errors
/// Returns the operation's [`StopReason`] if interrupted.
///
/// # Panics
/// Panics outside a context scope.
pub async fn run_with_timeout<F: Future>(operation: F) -> Result<F::Output, StopReason> {
    current().run_with_timeout(operation).await
}

/// Calls [`AsyncContext::run_without_timeout`] on the current level.
///
/// # Errors
/// Returns the operation's [`StopReason`] if interrupted.
///
/// # Panics
/// Panics outside a context scope.
pub async fn run_without_timeout<F: Future>(operation: F) -> Result<F::Output, StopReason> {
    current().run_without_timeout(operation).await
}

/// Calls [`AsyncContext::run_without_cancellation`] on the current level.
///
/// # Errors
/// Returns the operation's [`StopReason`] if interrupted.
///
/// # Panics
/// Panics outside a context scope.
pub async fn run_without_cancellation<F: Future>(operation: F) -> Result<F::Output, StopReason> {
    current().run_without_cancellation(operation).await
}

/// Check the current level without waiting.
pub fn check() -> Result<(), StopReason> {
    current().check()
}

/// Wait until the current level stops.
pub async fn done() -> StopReason {
    current().done().await
}

/// Spawn with an independent child token. The future decides when to observe cancellation.
pub fn spawn_child<F>(operation: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::spawn(scope(current().child(), operation))
}

/// Run a child task under the earlier of its timeout and the parent's deadline.
pub fn spawn_with_timeout<F>(timeout: std::time::Duration, operation: F) -> JoinHandle<Result<F::Output, StopReason>>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let child = current().with_timeout(timeout);

    tokio::spawn(async move { child.run_with_timeout(operation).await })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::Instant;
    #[cfg(feature = "request-metadata")]
    use uuid::Uuid;

    use super::{AsyncContext, StopReason};
    #[cfg(feature = "request-metadata")]
    use super::{scope, spawn};
    use crate::{set_deadline, set_timeout};
    #[cfg(feature = "request-metadata")]
    use crate::{set_user_id, user_id};

    #[tokio::test(start_paused = true)]
    async fn set_deadline_shortens_running_deadline() {
        let async_context = AsyncContext::new().with_deadline(Instant::now() + Duration::from_secs(20));
        let started_at = Instant::now();

        let run_result = async_context
            .run_with_timeout(async {
                set_deadline(Instant::now() + Duration::from_secs(5));

                tokio::time::sleep(Duration::from_secs(10)).await;
            })
            .await;

        assert_eq!(run_result, Err(StopReason::DeadlineExceeded));
        assert_eq!(started_at.elapsed(), Duration::from_secs(5));
    }

    #[tokio::test(start_paused = true)]
    async fn set_deadline_extends_running_deadline() {
        let async_context = AsyncContext::new().with_deadline(Instant::now() + Duration::from_secs(1));

        let run_result = async_context
            .run_with_timeout(async {
                set_deadline(Instant::now() + Duration::from_secs(10));

                tokio::time::sleep(Duration::from_secs(5)).await;
            })
            .await;

        assert_eq!(run_result, Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn set_timeout_shortens_running_deadline() {
        let async_context = AsyncContext::new().with_timeout(Duration::from_secs(20));
        let started_at = Instant::now();

        let run_result = async_context
            .run_with_timeout(async {
                set_timeout(Duration::from_secs(5));

                tokio::time::sleep(Duration::from_secs(10)).await;
            })
            .await;

        assert_eq!(run_result, Err(StopReason::DeadlineExceeded));
        assert_eq!(started_at.elapsed(), Duration::from_secs(5));
    }

    #[tokio::test(start_paused = true)]
    async fn set_timeout_extends_running_deadline() {
        let async_context = AsyncContext::new().with_timeout(Duration::from_secs(1));

        let run_result = async_context
            .run_with_timeout(async {
                set_timeout(Duration::from_secs(10));

                tokio::time::sleep(Duration::from_secs(5)).await;
            })
            .await;

        assert_eq!(run_result, Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn with_timeout_never_extends_deadline() {
        let async_context = AsyncContext::new().with_timeout(Duration::from_secs(1));

        let derived_context = async_context.with_timeout(Duration::from_secs(10));

        assert_eq!(derived_context.deadline(), async_context.deadline());
    }

    #[cfg(feature = "request-metadata")]
    #[tokio::test]
    async fn set_on_same_level_is_visible_to_caller() {
        let async_context = AsyncContext::new();
        let user_id = Uuid::new_v4();

        scope(async_context.clone(), async { set_user_id(user_id) }).await;

        assert_eq!(async_context.user_id(), Some(user_id));
    }

    #[cfg(feature = "request-metadata")]
    #[tokio::test]
    async fn set_on_derived_level_and_in_spawn_is_not_visible_to_parent() {
        let async_context = AsyncContext::new();

        let derived_context = async_context.with_tenant_id(Uuid::new_v4());

        scope(derived_context, async { set_user_id(Uuid::new_v4()) }).await;

        scope(async_context.clone(), async {
            spawn(async { set_user_id(Uuid::new_v4()) }).await.expect("spawned task panicked");

            assert_eq!(user_id(), None);
        })
        .await;

        assert_eq!(async_context.user_id(), None);
        assert_eq!(async_context.tenant_id(), None);
    }
}
