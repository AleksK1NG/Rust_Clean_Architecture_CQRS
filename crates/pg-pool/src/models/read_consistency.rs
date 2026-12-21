//! The level of consistency of reading.

/// The level of read consistency; the service chooses it itself, for example, according to the context of the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReadConsistency {
    /// Reading from the `read` pool (may lag if he looks at the replica)
    #[default]
    Eventual,
    /// Read from the `write` (read-your-writes) pool.
    Strong,
}
