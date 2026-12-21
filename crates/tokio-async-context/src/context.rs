use std::{
    any::{Any, TypeId},
    borrow::Cow,
    collections::HashMap,
    error::Error,
    fmt,
    marker::PhantomData,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};
use tokio::{sync::Notify, time::Instant};
use tokio_util::sync::CancellationToken;

type Value = Arc<dyn Any + Send + Sync>;

/// Mutable string-keyed values shared by every context derived from one request.
#[derive(Default)]
struct SharedValues(Mutex<HashMap<Cow<'static, str>, Value>>);

impl SharedValues {
    /// The map holds no invariants a panic could break, so a poisoned lock is recovered.
    fn lock(&self) -> MutexGuard<'_, HashMap<Cow<'static, str>, Value>> {
        self.0.lock().unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
    }
}

/// A typed key shared by every level of a request. Identity includes both name and type.
pub struct ContextKey<T> {
    name: &'static str,
    marker: PhantomData<fn(T) -> T>,
}

impl<T> Copy for ContextKey<T> {}

impl<T> Clone for ContextKey<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> ContextKey<T> {
    /// Declare a key in a const without allocating.
    pub const fn new(name: &'static str) -> Self {
        Self { name, marker: PhantomData }
    }
}

#[derive(Default)]
struct Shared {
    dynamic: OnceLock<SharedValues>,
    keyed: OnceLock<Mutex<HashMap<(&'static str, TypeId), Value>>>,
}

/// Clone shares one mutable level. Snapshots copy typed bindings. All levels share keyed values.
#[derive(Clone)]
pub struct AsyncContext {
    state: Arc<State>,
}

struct State {
    inner: Mutex<Inner>,
    deadline_changed: Notify,
    cancellation: CancellationToken,
    shared: Arc<Shared>,
}

#[derive(Clone, Default)]
struct Inner {
    deadline: Option<Instant>,
    inherited_deadline: Option<Instant>,
    values: HashMap<TypeId, Value>,
}

/// Assemble a root before allocating its shared state.
#[derive(Default)]
#[must_use]
pub struct ContextBuilder {
    inner: Inner,
    cancellation: Option<CancellationToken>,
}

impl ContextBuilder {
    /// Add a local typed binding.
    pub fn with<T: Any + Send + Sync>(mut self, context_value: T) -> Self {
        self.inner.values.insert(TypeId::of::<T>(), Arc::new(context_value));

        self
    }

    /// Set an absolute deadline.
    pub fn deadline(mut self, deadline: Instant) -> Self {
        self.inner.deadline = Some(deadline);

        self
    }

    /// Count time from this call.
    pub fn timeout(self, timeout: Duration) -> Self {
        self.deadline(Instant::now() + timeout)
    }

    /// Observe cancellation of the parent without cancelling it on local expiry.
    pub fn parent_cancellation(mut self, parent: CancellationToken) -> Self {
        self.cancellation = Some(parent.child_token());

        self
    }

    /// Create the root. No request metadata is generated.
    pub fn build(self) -> AsyncContext {
        AsyncContext::from_inner(self.inner, self.cancellation.unwrap_or_default(), Arc::default())
    }
}

impl Default for AsyncContext {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for AsyncContext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (deadline, binding_count) = {
            let level = self.lock();

            (level.deadline, level.values.len())
        };

        formatter
            .debug_struct("AsyncContext")
            .field("deadline", &deadline)
            .field("extension_count", &binding_count)
            .finish_non_exhaustive()
    }
}

impl AsyncContext {
    /// Create an empty root without a deadline or generated identifiers.
    #[must_use]
    pub fn new() -> Self {
        Self::builder().build()
    }

    /// Configure an empty root.
    pub fn builder() -> ContextBuilder {
        ContextBuilder::default()
    }

    fn from_inner(level: Inner, cancellation: CancellationToken, shared: Arc<Shared>) -> Self {
        Self {
            state: Arc::new(State {
                inner: Mutex::new(level),
                deadline_changed: Notify::new(),
                cancellation,
                shared,
            }),
        }
    }

    /// Fields hold no invariants a panic could break, so a poisoned lock is recovered.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.state.inner.lock().unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
    }

    /// Copy local bindings while sharing the cancellation signal and request-wide keys.
    #[must_use]
    pub fn snapshot(&self) -> Self {
        let level = self.lock().clone();

        Self::from_inner(level, self.cancellation(), Arc::clone(&self.state.shared))
    }

    pub(crate) fn deadline_changed(&self) -> &Notify {
        &self.state.deadline_changed
    }

    /// Absolute deadline of this level, if any. Enforced by [`run_with_timeout`](Self::run_with_timeout) and [`run_without_cancellation`](Self::run_without_cancellation).
    pub fn deadline(&self) -> Option<Instant> {
        self.lock().deadline
    }

    /// Cancellation token of this level (a cheap clone of the shared token).
    ///
    /// On a request boundary, `let _cancel_on_drop = async_context.cancellation().drop_guard();` cancels the context when the
    /// request future is dropped or completes.
    pub fn cancellation(&self) -> CancellationToken {
        self.state.cancellation.clone()
    }

    /// Creates a child with the earlier of the requested and inherited deadlines.
    /// Cancelling the child leaves the parent running.
    #[must_use]
    pub fn with_deadline(&self, deadline: Instant) -> Self {
        let child_context = self.child();

        child_context.set_deadline(deadline);

        child_context
    }

    /// New level with the deadline `now + timeout`, by the rules of [`with_deadline`](Self::with_deadline):
    /// it may shorten but never extend an inherited deadline.
    #[must_use]
    pub fn with_timeout(&self, timeout: Duration) -> Self {
        self.with_deadline(Instant::now() + timeout)
    }

    /// New level with a typed value. One value per concrete type: use distinct newtypes for distinct keys.
    /// Values need not implement `Clone`.
    #[must_use]
    pub fn with<T: Any + Send + Sync>(&self, context_value: T) -> Self {
        let mut level = self.lock().clone();

        level.values.insert(TypeId::of::<T>(), Arc::new(context_value));

        Self::from_inner(level, self.cancellation(), Arc::clone(&self.state.shared))
    }

    /// Updates the active timer without exceeding the deadline inherited at child creation.
    pub fn set_deadline(&self, deadline: Instant) {
        {
            let mut context_state = self.lock();
            context_state.deadline = Some(context_state.inherited_deadline.map_or(deadline, |limit| limit.min(deadline)));
        }

        self.state.deadline_changed.notify_waiters();
    }

    /// Replaces the deadline on this level with `now + timeout`, by the rules of [`set_deadline`](Self::set_deadline):
    /// the inherited deadline still applies.
    pub fn set_timeout(&self, timeout: Duration) {
        self.set_deadline(Instant::now() + timeout);
    }

    /// Puts a typed value on this level, replacing a value of the same type.
    pub fn insert<T: Any + Send + Sync>(&self, context_value: T) {
        let previous = self.lock().values.insert(TypeId::of::<T>(), Arc::new(context_value));

        // User destructors may read this same context.
        drop(previous);
    }

    /// Typed value of type `T` on this level, if present.
    pub fn get<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        self.lock().values.get(&TypeId::of::<T>())?.clone().downcast().ok()
    }

    /// Like [`get`](Self::get), but a missing value is [`ContextError::MissingValue`].
    pub fn require<T: Any + Send + Sync>(&self) -> Result<Arc<T>, ContextError> {
        self.get().ok_or(ContextError::MissingValue(std::any::type_name::<T>()))
    }

    /// Puts a value of any type under a string key into the request's shared map.
    ///
    /// Unlike `with`, it mutates in place: every context of the same request (derived with `with_*`, `child`,
    /// `context_scope`, carried into `spawn`) sees the value, including callers after the callee returns.
    /// Setting an existing key replaces its value.
    ///
    /// ```
    /// let async_context = tokio_async_context::AsyncContext::new();
    /// async_context.set("page_limit", 20_u32);
    /// assert_eq!(async_context.get_value::<u32>("page_limit").as_deref(), Some(&20));
    /// ```
    pub fn set<T: Any + Send + Sync>(&self, context_key: impl Into<Cow<'static, str>>, context_value: T) {
        let key = context_key.into();
        let storage = self.state.shared.dynamic.get_or_init(SharedValues::default);

        let previous = storage.lock().insert(key, Arc::new(context_value));

        drop(previous);
    }

    /// Value under `context_key` if it exists and has type `T`; `None` otherwise (missing key or other type).
    pub fn get_value<T: Any + Send + Sync>(&self, context_key: &str) -> Option<Arc<T>> {
        let context_value = self.state.shared.dynamic.get()?.lock().get(context_key)?.clone();

        context_value.downcast().ok()
    }

    /// Like `get_value`, but tells a missing key from a value of another type.
    pub fn require_value<T: Any + Send + Sync>(&self, context_key: &str) -> Result<Arc<T>, ContextError> {
        let context_value = self
            .state
            .shared
            .dynamic
            .get()
            .and_then(|storage| storage.lock().get(context_key).cloned())
            .ok_or_else(|| ContextError::MissingKey(context_key.to_owned()))?;

        context_value.downcast().map_err(|_| ContextError::TypeMismatch {
            key: context_key.to_owned(),
            expected: std::any::type_name::<T>(),
        })
    }

    /// Removes `context_key`; returns whether it was present.
    pub fn remove_value(&self, context_key: &str) -> bool {
        let previous = self.state.shared.dynamic.get().and_then(|storage| storage.lock().remove(context_key));

        previous.is_some()
    }

    /// Replace a shared binding under a typed key.
    pub fn set_key<T: Any + Send + Sync>(&self, key: ContextKey<T>, context_value: T) {
        let storage = self.state.shared.keyed.get_or_init(Mutex::default);

        let previous = storage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((key.name, TypeId::of::<T>()), Arc::new(context_value));

        drop(previous);
    }

    /// Read a shared typed binding without touching local or dynamic values.
    pub fn get_key<T: Any + Send + Sync>(&self, key: ContextKey<T>) -> Option<Arc<T>> {
        let storage = self.state.shared.keyed.get()?;
        let binding = storage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&(key.name, TypeId::of::<T>()))
            .cloned()?;

        binding.downcast().ok()
    }

    /// Read a required shared binding or report the missing key.
    pub fn require_key<T: Any + Send + Sync>(&self, key: ContextKey<T>) -> Result<Arc<T>, ContextError> {
        self.get_key(key).ok_or_else(|| ContextError::MissingKey(key.name.to_owned()))
    }

    /// Create a child with the parent's current deadline as an upper bound.
    #[must_use]
    pub fn child(&self) -> Self {
        self.child_with_token(self.state.cancellation.child_token())
    }

    fn child_with_token(&self, cancellation: CancellationToken) -> Self {
        let mut level = self.lock().clone();
        level.inherited_deadline = level.deadline;

        Self::from_inner(level, cancellation, Arc::clone(&self.state.shared))
    }

    pub(crate) fn child_without_timeout(&self) -> Self {
        let mut level = self.lock().clone();
        level.deadline = None;
        level.inherited_deadline = None;

        Self::from_inner(level, self.state.cancellation.child_token(), Arc::clone(&self.state.shared))
    }

    pub(crate) fn child_without_cancellation(&self) -> Self {
        self.child_with_token(CancellationToken::new())
    }

    /// Time left, zero after expiry, or None without a deadline.
    pub fn remaining(&self) -> Option<Duration> {
        self.deadline().map(|limit| limit.saturating_duration_since(Instant::now()))
    }

    /// True if the current time has reached the deadline.
    pub fn is_expired(&self) -> bool {
        self.deadline().is_some_and(|limit| limit <= Instant::now())
    }

    /// Check the cancellation signal without cloning it.
    pub fn is_cancelled(&self) -> bool {
        self.state.cancellation.is_cancelled()
    }

    /// Set an earlier timer on the current level. A longer timeout has no effect.
    pub fn shorten_timeout(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;

        {
            let mut level = self.lock();
            if level.deadline.is_some_and(|limit| limit <= deadline) {
                return;
            }

            level.deadline = Some(deadline);
        }

        self.state.deadline_changed.notify_waiters();
    }

    /// Cancels this level's token, and with it every level sharing the token or derived from it with `child()`.
    pub fn cancel(&self) {
        self.state.cancellation.cancel();
    }
}

/// Error of reading the context or its values.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContextError {
    /// No context is installed in the current task (outside [`scope`](crate::scope)).
    NotInScope,
    /// No typed value of this type; holds the type name.
    MissingValue(&'static str),
    /// No value under this string key.
    MissingKey(String),
    /// The string key holds a value of another type.
    TypeMismatch {
        /// The key that was read.
        key: String,
        /// Name of the requested type.
        expected: &'static str,
    },
}

impl fmt::Display for ContextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInScope => formatter.write_str("async context is not installed in this scope"),
            Self::MissingValue(missing_type_name) => write!(formatter, "context value is missing: {missing_type_name}"),
            Self::MissingKey(context_key) => write!(formatter, "context key is missing: {context_key}"),
            Self::TypeMismatch {
                key: context_key,
                expected: expected_type_name,
            } => write!(
                formatter,
                "context key {context_key} holds a value of another type, expected {expected_type_name}"
            ),
        }
    }
}

impl Error for ContextError {}

tokio::task_local! {
    pub(crate) static CURRENT: AsyncContext;
}

/// Handle to the current level, or [`ContextError::NotInScope`] outside a scope.
pub fn try_current() -> Result<AsyncContext, ContextError> {
    CURRENT.try_with(Clone::clone).map_err(|_| ContextError::NotInScope)
}

/// Handle to the current level (the same level, not a copy).
///
/// # Panics
///
/// Outside a scope. Use [`try_current`] at boundaries where the context is optional.
#[track_caller]
pub fn current() -> AsyncContext {
    try_current().expect("async context is not installed; use scope or #[async_context]")
}

/// Typed value of type `T` on the current level. `None` means `T` is absent.
///
/// # Panics
///
/// Outside a scope: an absent scope is a programming error. Use [`try_get`] where it is optional.
pub fn get<T: Any + Send + Sync>() -> Option<Arc<T>> {
    current().get()
}

/// Like [`get`], but returns [`ContextError::NotInScope`] instead of panicking.
pub fn try_get<T: Any + Send + Sync>() -> Result<Option<Arc<T>>, ContextError> {
    Ok(try_current()?.get())
}

/// Typed value of type `T`. Errors: [`ContextError::NotInScope`], [`ContextError::MissingValue`].
pub fn require<T: Any + Send + Sync>() -> Result<Arc<T>, ContextError> {
    try_current()?.require()
}

/// Cancellation token of the current level. Panics outside a scope.
pub fn cancellation() -> CancellationToken {
    current().cancellation()
}

/// Deadline of the current level. Panics outside a scope.
pub fn deadline() -> Option<Instant> {
    current().deadline()
}

/// Updates the active deadline within the inherited limit. Panics outside scope.
pub fn set_deadline(deadline: Instant) {
    current().set_deadline(deadline);
}

/// Updates the active timeout within the inherited limit.
/// Panics outside scope.
///
/// A per-method timeout is one line at the top of a handler that runs on the boundary's level:
///
/// ```
/// # use std::time::Duration;
/// # use tokio_async_context as context;
/// # async fn handler() {
/// context::set_timeout(Duration::from_secs(5));
/// # }
/// ```
pub fn set_timeout(timeout: Duration) {
    current().set_timeout(timeout);
}

/// Puts a typed value on the current level. Panics outside scope.
pub fn insert<T: Any + Send + Sync>(context_value: T) {
    current().insert(context_value);
}

/// Puts a value under `context_key` into the current request's shared map. Panics outside scope.
pub fn set<T: Any + Send + Sync>(context_key: impl Into<Cow<'static, str>>, context_value: T) {
    current().set(context_key, context_value);
}

/// Value under `context_key` of type `T`; `None` for a missing key or another type. Panics outside scope.
pub fn get_value<T: Any + Send + Sync>(context_key: &str) -> Option<Arc<T>> {
    current().get_value(context_key)
}

/// Value under `context_key`. Errors: `NotInScope`, `MissingKey`, `TypeMismatch`.
pub fn require_value<T: Any + Send + Sync>(context_key: &str) -> Result<Arc<T>, ContextError> {
    try_current()?.require_value(context_key)
}

/// For code that may run outside a request: `Err(NotInScope)` instead of a panic.
pub fn try_get_value<T: Any + Send + Sync>(context_key: &str) -> Result<Option<Arc<T>>, ContextError> {
    Ok(try_current()?.get_value(context_key))
}

/// Removes `context_key` from the current request's shared map; returns whether it was present. Panics outside scope.
pub fn remove_value(context_key: &str) -> bool {
    current().remove_value(context_key)
}

/// Replace a shared typed binding in the current request.
pub fn set_key<T: Any + Send + Sync>(key: ContextKey<T>, context_value: T) {
    current().set_key(key, context_value);
}

/// Read a shared typed binding.
pub fn get_key<T: Any + Send + Sync>(key: ContextKey<T>) -> Option<Arc<T>> {
    current().get_key(key)
}

/// Report a missing scope or missing typed key.
pub fn require_key<T: Any + Send + Sync>(key: ContextKey<T>) -> Result<Arc<T>, ContextError> {
    try_current()?.require_key(key)
}

/// Time remaining on this level.
pub fn remaining() -> Option<Duration> {
    current().remaining()
}

/// Whether this level has expired.
pub fn is_expired() -> bool {
    current().is_expired()
}

/// Whether this level was cancelled.
pub fn is_cancelled() -> bool {
    current().is_cancelled()
}

/// Restrict the existing timer to at most this duration.
pub fn shorten_timeout(timeout: Duration) {
    current().shorten_timeout(timeout);
}
