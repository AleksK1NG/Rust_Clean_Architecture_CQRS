//! The same row and typed query API for borrowed and contextual executors.

use tokio_postgres::{
    Row,
    types::{FromSqlOwned, ToSql},
};

use crate::{DBTxConn, DbError, DbExecutor};

#[cfg(feature = "transaction-context")]
use crate::context::QueryLease;

/// A connection held for the duration of a single query.
#[doc(hidden)]
pub struct QueryHandle<'db>(Source<'db>);

enum Source<'db> {
    Borrowed(DBTxConn<'db>),
    #[cfg(feature = "transaction-context")]
    Context(QueryLease),
}

impl QueryHandle<'_> {
    #[cfg(feature = "transaction-context")]
    pub(crate) fn contextual(lease: QueryLease) -> Self {
        Self(Source::Context(lease))
    }

    fn session(&self) -> Result<DBTxConn<'_>, DbError> {
        match &self.0 {
            Source::Borrowed(session) => Ok(*session),
            #[cfg(feature = "transaction-context")]
            Source::Context(lease) => lease.session(),
        }
    }

    fn success(self) {
        #[cfg(feature = "transaction-context")]
        if let Source::Context(lease) = self.0 {
            lease.success();
        }
    }
}

/// Query convenience methods. Import this trait alongside `DbExecutor`.
///
/// Each operation prepares fixed SQL through the session cache, binds its parameters
/// and releases its query handle after receiving the result. For dynamically generated
/// SQL use the driver's uncached path instead. All conversions preserve their cause.
///
/// # Errors
/// Methods propagate session and PostgreSQL errors. Typed queries preserve mapping failures
/// in [`DbError::Decode`]. Only `query_opt` and `query_opt_as` accept zero rows as `None`.
pub trait DbExecutorExt: Sync {
    #[doc(hidden)]
    fn query_handle(&self) -> impl Future<Output = Result<QueryHandle<'_>, DbError>> + Send;

    /// Execute a statement and return the affected row count.
    fn execute(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<u64, DbError>> + Send {
        async move {
            let handle = self.query_handle().await?;
            let session = handle.session()?;

            let statement = session.prepare_cached(sql).await?;
            let affected_rows = session.execute(&statement, parameters).await?;

            handle.success();

            Ok(affected_rows)
        }
    }

    /// Fetch all rows, including an empty result.
    fn query(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<Vec<Row>, DbError>> + Send {
        async move {
            let handle = self.query_handle().await?;
            let session = handle.session()?;

            let statement = session.prepare_cached(sql).await?;
            let rows = session.query(&statement, parameters).await?;

            handle.success();

            Ok(rows)
        }
    }

    /// Fetch exactly one row. Missing or extra rows are errors.
    fn query_one(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<Row, DbError>> + Send {
        async move {
            let handle = self.query_handle().await?;
            let session = handle.session()?;

            let statement = session.prepare_cached(sql).await?;
            let row = session.query_one(&statement, parameters).await?;

            handle.success();

            Ok(row)
        }
    }

    /// Fetch zero or one row. Extra rows are an error.
    fn query_opt(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<Option<Row>, DbError>> + Send {
        async move {
            let handle = self.query_handle().await?;
            let session = handle.session()?;

            let statement = session.prepare_cached(sql).await?;
            let row = session.query_opt(&statement, parameters).await?;

            handle.success();

            Ok(row)
        }
    }

    /// Decode all rows with the application's TryFrom implementation.
    fn query_as<T>(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<Vec<T>, DbError>> + Send
    where
        T: for<'row> TryFrom<&'row Row>,
        for<'row> <T as TryFrom<&'row Row>>::Error: Into<anyhow::Error>,
    {
        async move {
            let rows = self.query(sql, parameters).await?;

            rows.iter().map(decode).collect()
        }
    }

    /// Decode exactly one row.
    fn query_one_as<T>(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<T, DbError>> + Send
    where
        T: for<'row> TryFrom<&'row Row>,
        for<'row> <T as TryFrom<&'row Row>>::Error: Into<anyhow::Error>,
    {
        async move {
            let row = self.query_one(sql, parameters).await?;

            decode(&row)
        }
    }

    /// Return None only for a missing row. A failed conversion is an error.
    fn query_opt_as<T>(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<Option<T>, DbError>> + Send
    where
        T: for<'row> TryFrom<&'row Row>,
        for<'row> <T as TryFrom<&'row Row>>::Error: Into<anyhow::Error>,
    {
        async move {
            let row = self.query_opt(sql, parameters).await?;

            row.as_ref().map(decode).transpose()
        }
    }

    /// Decode the first column of exactly one row.
    fn query_scalar<T: FromSqlOwned>(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<T, DbError>> + Send {
        async move {
            let row = self.query_one(sql, parameters).await?;

            Ok(row.try_get(0)?)
        }
    }

    /// Execute a SELECT EXISTS(...) query returning one boolean.
    fn exists(&self, sql: &str, parameters: &[&(dyn ToSql + Sync)]) -> impl Future<Output = Result<bool, DbError>> + Send {
        self.query_scalar(sql, parameters)
    }
}

impl<T: DbExecutor + ?Sized> DbExecutorExt for T {
    async fn query_handle(&self) -> Result<QueryHandle<'_>, DbError> {
        Ok(QueryHandle(Source::Borrowed(self.as_conn())))
    }
}

fn decode<'row, T: TryFrom<&'row Row>>(row: &'row Row) -> Result<T, DbError>
where
    T::Error: Into<anyhow::Error>,
{
    T::try_from(row).map_err(|error| DbError::Decode(error.into()))
}
