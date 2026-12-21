#![cfg_attr(all(feature = "macros", feature = "request-metadata"), doc = include_str!("../README.md"))]
//! Task-local typed values, cancellation and deadlines. Optional features: `macros` and `request-metadata`.
//! Compilation errors when using attributes incorrectly.
//!
//! ```compile_fail
//! use tokio_async_context::async_context;
//!
//! #[async_context]
//! async fn missing_binding() {}
//! ```
//!
//! ```compile_fail
//! use tokio_async_context::context_scope;
//!
//! #[context_scope]
//! async fn missing_values() {}
//! ```
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate self as tokio_async_context;

mod context;
mod execution;
#[cfg(feature = "request-metadata")]
mod metadata;

#[cfg(feature = "request-metadata")]
pub use metadata::*;

pub use context::*;
pub use execution::*;
#[cfg(feature = "macros")]
pub use tokio_async_context_macros::{async_context, context_scope};
pub use tokio_util::sync::CancellationToken;
#[cfg(feature = "request-metadata")]
pub use uuid::Uuid;
