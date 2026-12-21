//! Order invariants and lifecycle. No dependency on HTTP, storage or the application layer.

mod billing_operation;
mod checkout;
mod constants;
mod errors;
mod events;
mod identifiers;
mod order;
mod order_item;
mod order_search_projection;
mod order_status;
mod values;

pub(crate) use billing_operation::BillingSnapshot;
pub use billing_operation::{BillingKind, BillingOperation, BillingStatus};
pub use checkout::*;
pub(crate) use constants::ORDER_CURRENCY;
pub use errors::OrderError;
pub use events::OrderEventType;
pub use identifiers::{BillingOperationId, CustomerId, OrderId, OrderItemId, ProductId};
pub use order::Order;
pub(crate) use order::OrderSnapshot;
pub use order_item::{CatalogProduct, OrderItem};
pub use order_search_projection::OrderSearchProjection;
pub use order_status::OrderStatus;
pub use values::{CountryCode, Currency, Email, Money, OrderNumber, OrderVersion, Quantity, Sku, TaxRate};

#[cfg(test)]
#[path = "../../../tests/unit/orders/mod.rs"]
mod tests;
