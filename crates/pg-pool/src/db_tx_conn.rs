//! [`DBTxConn`]: A common type of “connection or transaction” for repository methods.

use bytes::Bytes;
use deadpool_postgres::{Object, Transaction};
use tokio_postgres::types::{ToSql, Type};
use tokio_postgres::{CopyInSink, CopyOutStream, Error, Row, RowStream, Statement};

/// A borrowed pool connection or transaction for executing repository queries.
///
/// The use case owns the transaction boundary. Copies of the handle can submit concurrent
/// queries with `try_join!`, which tokio-postgres pipelines on the same connection.
#[derive(Clone, Copy)]
pub enum DBTxConn<'a> {
    /// Pooled connection using PostgreSQL autocommit and the session timeout.
    Conn(&'a Object),
    /// Open transaction. Statements see earlier writes within the same transaction.
    Tx(&'a Transaction<'a>),
}

impl<'a> From<&'a Object> for DBTxConn<'a> {
    /// Borrows a pooled connection for autocommit queries.
    fn from(conn: &'a Object) -> Self {
        Self::Conn(conn)
    }
}

impl<'a> From<&'a Transaction<'a>> for DBTxConn<'a> {
    /// Borrows an open transaction.
    fn from(tx: &'a Transaction<'a>) -> Self {
        Self::Tx(tx)
    }
}

impl DBTxConn<'_> {
    /// Prepares a statement through deadpool's per-connection cache.
    ///
    /// # Errors
    ///
    /// Returns an error when preparation fails.
    pub async fn prepare_cached(&self, sql: &str) -> Result<Statement, Error> {
        match self {
            Self::Conn(conn) => conn.prepare_cached(sql).await,
            Self::Tx(tx) => tx.prepare_cached(sql).await,
        }
    }

    /// Executes the query and returns all rows.
    ///
    /// # Errors
    ///
    /// Returns an error if execution or the connection fails.
    pub async fn query(&self, statement: &Statement, parameters: &[&(dyn ToSql + Sync)]) -> Result<Vec<Row>, Error> {
        match self {
            Self::Conn(conn) => conn.query(statement, parameters).await,
            Self::Tx(tx) => tx.query(statement, parameters).await,
        }
    }

    /// Performs a request that returns exactly one line.
    ///
    /// # Errors
    ///
    /// Error of execution of a request, connection, or strings is not one.
    pub async fn query_one(&self, statement: &Statement, parameters: &[&(dyn ToSql + Sync)]) -> Result<Row, Error> {
        match self {
            Self::Conn(conn) => conn.query_one(statement, parameters).await,
            Self::Tx(tx) => tx.query_one(statement, parameters).await,
        }
    }

    /// Performs a request that returns no more than one line.
    ///
    /// # Errors
    ///
    /// Error of execution of a request, connection, or strings more than one.
    pub async fn query_opt(&self, statement: &Statement, parameters: &[&(dyn ToSql + Sync)]) -> Result<Option<Row>, Error> {
        match self {
            Self::Conn(conn) => conn.query_opt(statement, parameters).await,
            Self::Tx(tx) => tx.query_opt(statement, parameters).await,
        }
    }

    /// Fulfills the request and returns the number of lines affected.
    ///
    /// # Errors
    ///
    /// Returns an error if execution or the connection fails.
    pub async fn execute(&self, statement: &Statement, parameters: &[&(dyn ToSql + Sync)]) -> Result<u64, Error> {
        match self {
            Self::Conn(conn) => conn.execute(statement, parameters).await,
            Self::Tx(tx) => tx.execute(statement, parameters).await,
        }
    }

    /// Prepares a cached statement with explicit PostgreSQL parameter types.
    ///
    /// # Errors
    ///
    /// Returns an error when preparation fails.
    pub async fn prepare_typed_cached(&self, sql: &str, parameter_types: &[Type]) -> Result<Statement, Error> {
        match self {
            Self::Conn(conn) => conn.prepare_typed_cached(sql, parameter_types).await,
            Self::Tx(tx) => tx.prepare_typed_cached(sql, parameter_types).await,
        }
    }

    /// Streams rows without collecting the entire result. Consume the stream before ending the transaction.
    ///
    /// # Errors
    ///
    /// Returns an error when the query fails to start. Later errors are returned by the stream.
    pub async fn query_raw(&self, statement: &Statement, parameters: &[&(dyn ToSql + Sync)]) -> Result<RowStream, Error> {
        match self {
            Self::Conn(conn) => conn.query_raw(statement, parameters.iter().copied()).await,
            Self::Tx(tx) => tx.query_raw(statement, parameters.iter().copied()).await,
        }
    }

    /// Executes one or more trusted SQL commands without bind parameters.
    ///
    /// # Errors
    ///
    /// Returns the first error reported by PostgreSQL or the connection.
    pub async fn batch_execute(&self, sql: &str) -> Result<(), Error> {
        match self {
            Self::Conn(conn) => conn.batch_execute(sql).await,
            Self::Tx(tx) => tx.batch_execute(sql).await,
        }
    }

    /// Starts `COPY FROM STDIN`. Finish the sink and await its result before committing.
    ///
    /// # Errors
    ///
    /// Returns an error if PostgreSQL rejects the command or the connection fails.
    pub async fn copy_in(&self, sql: &str) -> Result<CopyInSink<Bytes>, Error> {
        match self {
            Self::Conn(conn) => conn.copy_in(sql).await,
            Self::Tx(tx) => tx.copy_in(sql).await,
        }
    }

    /// Starts `COPY TO STDOUT`. Drain the stream before ending the transaction.
    ///
    /// # Errors
    ///
    /// Returns an error when COPY fails to start. Later errors are returned by the stream.
    pub async fn copy_out(&self, sql: &str) -> Result<CopyOutStream, Error> {
        match self {
            Self::Conn(conn) => conn.copy_out(sql).await,
            Self::Tx(tx) => tx.copy_out(sql).await,
        }
    }
}
