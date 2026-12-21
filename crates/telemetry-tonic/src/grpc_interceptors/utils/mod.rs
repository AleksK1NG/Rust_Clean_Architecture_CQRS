//! Helpers interceptors.

use std::{future::Future, pin::Pin};

pub(super) mod grpc_status;
pub(super) mod grpc_timeout;
pub(super) mod metadata_format;

/// The service's future response.
pub(super) type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;
