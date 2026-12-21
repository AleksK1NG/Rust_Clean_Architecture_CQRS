use super::constants::{
    INVALID_SNAPSHOT_MESSAGE, INVALID_TRANSITION_MESSAGE, PRODUCT_UNAVAILABLE_MESSAGE, STALE_BILLING_OPERATION_MESSAGE, TOTAL_OVERFLOW_MESSAGE,
    VERSION_OVERFLOW_MESSAGE,
};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OrderError {
    #[error("{}", INVALID_TRANSITION_MESSAGE)]
    InvalidTransition,
    #[error("{}", STALE_BILLING_OPERATION_MESSAGE)]
    StaleBillingOperation,
    #[error("{}", PRODUCT_UNAVAILABLE_MESSAGE)]
    ProductUnavailable,
    #[error("{}", TOTAL_OVERFLOW_MESSAGE)]
    TotalOverflow,
    #[error("{}", VERSION_OVERFLOW_MESSAGE)]
    VersionOverflow,
    #[error("{}", INVALID_SNAPSHOT_MESSAGE)]
    InvalidSnapshot,
}
