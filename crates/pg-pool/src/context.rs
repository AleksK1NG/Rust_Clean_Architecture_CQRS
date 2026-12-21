//! Transaction routing for the current Tokio task. No connection is acquired on scope entry.
//! A spawned task has its own context. Use the strict executor for operations that need a lock.

use std::{
    future::Future,
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use tokio::time::Instant;

use crate::{
    DBTxConn, DbError, DbExecutorExt, DbPool, IsolationLevel, Object, TransactionOptions,
    options::{check_deadline, within},
    query::QueryHandle,
};

tokio::task_local! {
    static CURRENT: Arc<Mutex<Slot>>;
}

enum Slot {
    Idle,
    Changing,
    Active(Arc<Session>),
}

type Scope = Arc<Mutex<Slot>>;

fn lock(scope: &Scope) -> MutexGuard<'_, Slot> {
    scope.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Install an empty context at request entry. Nested middleware retains the outer scope.
pub async fn scope<F: Future>(operation: F) -> F::Output {
    if CURRENT.try_with(|_| ()).is_ok() {
        return operation.await;
    }

    CURRENT.scope(Arc::new(Mutex::new(Slot::Idle)), operation).await
}

/// Only a confirmed COMMIT or ROLLBACK can return this connection to the pool.
struct Session {
    pool: Arc<()>,
    conn: Option<Object>,
    deadline: Option<Instant>,
    busy: AtomicBool,
    rollback_only: AtomicBool,
}

impl Session {
    fn connection(&self) -> Result<&Object, DbError> {
        self.conn.as_ref().ok_or(DbError::TransactionClosed)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            // Cancellation can interrupt BEGIN, a query, or even the final acknowledgement.
            drop(Object::take(conn));
        }
    }
}

/// A manual transaction is valid only in the task and scope that opened it.
#[must_use = "keep this guard until commit or rollback"]
pub struct ContextTransaction {
    scope: Weak<Mutex<Slot>>,
}

impl Drop for ContextTransaction {
    fn drop(&mut self) {
        if let Some(scope) = self.scope.upgrade() {
            let previous = std::mem::replace(&mut *lock(&scope), Slot::Idle);

            drop(previous);
        }
    }
}

impl ContextTransaction {
    /// Commit the current transaction. A lost acknowledgement has an unknown outcome.
    ///
    /// # Errors
    /// An invalid scope, unfinished query, deadline or prior query failure prevents commit. A transport failure can leave the outcome unknown.
    pub async fn commit(self) -> Result<(), DbError> {
        self.finish(true).await
    }

    /// Discard all changes and wait for confirmation.
    ///
    /// # Errors
    /// The transaction is invalid, busy or PostgreSQL did not confirm rollback.
    pub async fn rollback(self) -> Result<(), DbError> {
        self.finish(false).await
    }

    async fn finish(self, commit: bool) -> Result<(), DbError> {
        let scope = CURRENT.try_with(Arc::clone).map_err(|_| DbError::TransactionContextMissing)?;
        if !self.scope.ptr_eq(&Arc::downgrade(&scope)) {
            return Err(DbError::TransactionClosed);
        }

        // Keep the slot occupied during the await so no query can fall through to autocommit.
        let Slot::Active(session) = std::mem::replace(&mut *lock(&scope), Slot::Changing) else {
            return Err(DbError::TransactionClosed);
        };

        let mut session = Arc::try_unwrap(session).map_err(|_| DbError::TransactionBusy)?;

        if commit {
            if session.rollback_only.load(Ordering::Acquire) {
                return Err(DbError::RollbackRequired);
            }

            check_deadline(session.deadline)?;

            session.connection()?.batch_execute("COMMIT").await.map_err(DbError::commit)?;
        } else {
            session.connection()?.batch_execute("ROLLBACK").await?;
        }

        drop(session.conn.take());

        Ok(())
    }
}

/// An executor that resolves the current session on each call.
pub struct ContextExecutor<'pool> {
    pool: &'pool DbPool,
    required: Option<Weak<Session>>,
}

impl ContextExecutor<'_> {
    fn active(&self) -> Result<Option<Arc<Session>>, DbError> {
        let active = CURRENT
            .try_with(|scope| match &*lock(scope) {
                Slot::Idle => Ok(None),
                Slot::Changing => Err(DbError::TransactionBusy),
                Slot::Active(session) if !Arc::ptr_eq(&session.pool, &self.pool.identity) => Err(DbError::TransactionPoolMismatch),
                Slot::Active(session) => Ok(Some(Arc::clone(session))),
            })
            .unwrap_or(Ok(None))?;

        if let Some(required) = &self.required
            && !active.as_ref().is_some_and(|session| required.ptr_eq(&Arc::downgrade(session)))
        {
            return Err(DbError::TransactionClosed);
        }

        Ok(active)
    }
}

/// A cancelled query poisons the transaction even if its caller catches the cancellation.
pub(crate) struct QueryLease {
    autocommit: Option<Box<Object>>,
    session: Option<Arc<Session>>,
    completed: bool,
}

impl QueryLease {
    pub(crate) fn session(&self) -> Result<DBTxConn<'_>, DbError> {
        if let Some(session) = &self.session {
            return Ok(session.connection()?.into());
        }

        self.autocommit.as_deref().map(Into::into).ok_or(DbError::TransactionClosed)
    }

    pub(crate) fn success(mut self) {
        self.completed = true;
    }
}

impl Drop for QueryLease {
    fn drop(&mut self) {
        if let Some(session) = &self.session {
            if !self.completed {
                session.rollback_only.store(true, Ordering::Release);
            }

            session.busy.store(false, Ordering::Release);
        }
    }
}

impl DbExecutorExt for ContextExecutor<'_> {
    async fn query_handle(&self) -> Result<QueryHandle<'_>, DbError> {
        let session = self.active()?;

        let autocommit = if let Some(session) = &session {
            check_deadline(session.deadline)?;

            if session.busy.swap(true, Ordering::Acquire) {
                return Err(DbError::TransactionBusy);
            }

            if session.rollback_only.load(Ordering::Acquire) {
                session.busy.store(false, Ordering::Release);
                return Err(DbError::RollbackRequired);
            }

            None
        } else {
            Some(Box::new(self.pool.get_conn().await?))
        };

        Ok(QueryHandle::contextual(QueryLease {
            autocommit,
            session,
            completed: false,
        }))
    }
}

impl DbPool {
    /// Resolve a transaction in this task, otherwise use one autocommit checkout per statement.
    pub fn executor(&self) -> ContextExecutor<'_> {
        let required = CURRENT
            .try_with(|scope| match &*lock(scope) {
                Slot::Active(session) => Some(Arc::downgrade(session)),
                _ => None,
            })
            .ok()
            .flatten();

        ContextExecutor { pool: self, required }
    }

    /// Pin queries to the current transaction. An expired handle cannot switch to another one.
    ///
    /// # Errors
    /// No transaction, another pool, or a transaction changing state.
    pub fn transaction_executor(&self) -> Result<ContextExecutor<'_>, DbError> {
        let session = self.executor().active()?.ok_or(DbError::TransactionRequired)?;

        Ok(ContextExecutor {
            pool: self,
            required: Some(Arc::downgrade(&session)),
        })
    }

    /// Start a manual transaction in an installed context.
    ///
    /// # Errors
    /// See [`Self::start_transaction_with`] for context and connection failures.
    pub async fn start_transaction(&self) -> Result<ContextTransaction, DbError> {
        self.start_transaction_with(TransactionOptions::new()).await
    }

    /// Reserve the task's transaction slot before the first await.
    ///
    /// # Errors
    /// The scope is missing or occupied, checkout failed, or PostgreSQL rejected the transaction.
    pub async fn start_transaction_with(&self, options: TransactionOptions) -> Result<ContextTransaction, DbError> {
        let scope = CURRENT.try_with(Arc::clone).map_err(|_| DbError::TransactionContextMissing)?;

        {
            let mut slot = lock(&scope);
            if !matches!(*slot, Slot::Idle) {
                return Err(DbError::TransactionAlreadyActive);
            }

            *slot = Slot::Changing;
        }

        let guard = ContextTransaction { scope: Arc::downgrade(&scope) };

        let session = within(options.deadline, async {
            let conn = self.get_conn().await?;

            let session = Session {
                pool: Arc::clone(&self.identity),
                conn: Some(conn),
                deadline: options.deadline,
                busy: AtomicBool::new(false),
                rollback_only: AtomicBool::new(false),
            };

            session.connection()?.batch_execute(&begin_sql(options)?).await?;

            options.apply(session.connection()?, self.statement_timeout).await?;

            Ok::<_, DbError>(session)
        })
        .await?;

        *lock(&scope) = Slot::Active(Arc::new(session));

        Ok(guard)
    }

    /// Run one atomic block without passing a transaction through repository signatures.
    ///
    /// # Errors
    /// Returns the application error after rollback or the database error during setup or completion.
    pub async fn transaction_scope<T, E>(&self, operation: impl Future<Output = Result<T, E>>) -> Result<T, E>
    where
        E: From<DbError> + Into<anyhow::Error>,
    {
        self.transaction_scope_with(TransactionOptions::new(), operation).await
    }

    /// Start, run, and finish a contextual transaction. Nested starts fail before checkout.
    ///
    /// # Errors
    /// Same as [`Self::transaction_scope`], including deadline expiry before commit.
    pub async fn transaction_scope_with<T, E>(&self, options: TransactionOptions, operation: impl Future<Output = Result<T, E>>) -> Result<T, E>
    where
        E: From<DbError> + Into<anyhow::Error>,
    {
        scope(async {
            let tx = self.start_transaction_with(options).await?;

            match within(options.deadline, operation).await {
                Ok(output) => {
                    tx.commit().await?;

                    Ok(output)
                }
                Err(error) => Err(DbError::after_rollback(error, tx.rollback().await)),
            }
        })
        .await
    }
}

/// Only fixed keywords enter the statement. Duration values are bound separately.
fn begin_sql(options: TransactionOptions) -> Result<String, DbError> {
    let isolation = match options.isolation {
        None => "",
        Some(IsolationLevel::ReadUncommitted) => " ISOLATION LEVEL READ UNCOMMITTED",
        Some(IsolationLevel::ReadCommitted) => " ISOLATION LEVEL READ COMMITTED",
        Some(IsolationLevel::RepeatableRead) => " ISOLATION LEVEL REPEATABLE READ",
        Some(IsolationLevel::Serializable) => " ISOLATION LEVEL SERIALIZABLE",
        Some(_) => return Err(DbError::UnsupportedIsolation),
    };

    let access = if options.read_only { "READ ONLY" } else { "READ WRITE" };

    Ok(format!("BEGIN{isolation} {access}"))
}
