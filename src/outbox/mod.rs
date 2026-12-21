//! Store each event in the same transaction as the change it describes.
//! [`relay::OutboxRelay`] locks pending events and passes them to the publisher.

mod constants;
pub mod errors;
pub mod models;
pub mod publisher;
pub mod publisher_traits;
pub mod relay;
pub mod repository;
pub mod repository_traits;
