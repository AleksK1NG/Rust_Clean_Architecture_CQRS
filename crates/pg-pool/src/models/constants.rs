//! Pool tags in metrics.

/// The single pool mark [`crate::DbPool`].
pub(crate) const MAIN_POOL_NAME: &str = "main";

/// Label pool record.
pub(crate) const WRITE_POOL_NAME: &str = "write";

/// A reading pool mark.
pub(crate) const READ_POOL_NAME: &str = "read";

/// The name of the tag is Pula.
pub(crate) const POOL_LABEL: &str = "pool";
