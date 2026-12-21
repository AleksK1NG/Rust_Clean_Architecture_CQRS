//! Microservice orders for Clean Architecture.

// Warn about unwrap() calls that can panic on None or Err.
#![warn(clippy::unwrap_used)]
// Warn about expect() calls that panic with a custom message.
#![warn(clippy::expect_used)]
// Flag discarded results such as let _ = ... on a database write.
#![warn(clippy::let_underscore_must_use)]

pub mod app;
pub mod config;
pub mod infra;
pub mod orders;
pub mod outbox;

#[cfg(test)]
#[path = "../tests/unit/constants.rs"]
mod test_constants;
