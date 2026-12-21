// Operations shared by the relay and repository.
pub(super) const LOCK_EVENTS_ERROR: &str = "lock unprocessed outbox events";
pub(super) const MARK_PROCESSED_ERROR: &str = "mark outbox events processed";
pub(super) const DELETE_PROCESSED_ERROR: &str = "delete processed outbox events";

// Relay.
pub(super) const PUBLISH_BATCH_TIMEOUT_ERROR: &str = "publish outbox batch timed out";
pub(super) const BEGIN_TRANSACTION_ERROR: &str = "failed to begin transaction";
pub(super) const COMMIT_TRANSACTION_ERROR: &str = "failed to commit transaction";
pub(super) const ROLLBACK_EMPTY_BATCH_ERROR: &str = "failed to roll back empty batch";
pub(super) const ROLLBACK_UNPUBLISHED_BATCH_ERROR: &str = "failed to roll back unpublished batch";
pub(super) const ROLLBACK_EMPTY_CLEANUP_BATCH_ERROR: &str = "failed to roll back empty cleanup batch";
pub(super) const PUBLISH_EVENTS_ERROR: &str = "publish outbox events";
