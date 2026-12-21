//! Outbound HTTP clients and order processing limits.

use super::constants::{INVALID_BILLING_LOCK_DURATION, INVALID_CHECKOUT_SETTINGS};
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};

use serde::Deserialize;

use super::client::service_endpoint;

/// Base URL and request timeout for one HTTP client.
#[derive(Debug, Clone, Deserialize)]
pub struct ClientSettings {
    pub endpoint: String,
    pub timeout_ms: NonZeroU64,
}

/// Restrictions on ordering and processing operations.
#[derive(Debug, Clone, Deserialize)]
pub struct OrdersSettings {
    pub catalog: ClientSettings,
    pub billing: ClientSettings,
    pub tax_rate_bps: u16,
    pub courier_shipping: i64,
    pub max_items: NonZeroUsize,
    pub max_quantity: NonZeroU32,
    pub max_list_limit: NonZeroU32,
    pub billing_poll_ms: NonZeroU64,
    pub billing_retry_ms: NonZeroU64,
    pub billing_lock_ms: NonZeroU64,
}

impl OrdersSettings {
    /// Checks URLs, interval ranges and lock retention time.
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.tax_rate_bps <= 10000 && self.courier_shipping >= 0 && self.max_items.get() <= 50,
            INVALID_CHECKOUT_SETTINGS
        );

        service_endpoint(&self.catalog.endpoint)?;
        service_endpoint(&self.billing.endpoint)?;

        i64::try_from(self.billing_lock_ms.get())?;
        i64::try_from(self.billing_retry_ms.get())?;

        anyhow::ensure!(
            self.billing_lock_ms.get() > self.billing.timeout_ms.get().saturating_mul(2),
            INVALID_BILLING_LOCK_DURATION
        );

        Ok(())
    }
}
