//! Domain-neutral infrastructure: database, observability, middleware, metrics.

pub mod constants;
pub mod http_errors;
pub mod kafka;

pub mod metrics;
pub mod middleware;
pub mod observability;
