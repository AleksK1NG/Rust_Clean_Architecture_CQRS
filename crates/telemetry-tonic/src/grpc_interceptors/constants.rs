//! Interceptor constants.

/// gRPC code in the headers of the answer (trailers-only answer with error).
pub(super) const GRPC_STATUS_HEADER: &str = "grpc-status";

/// Deadline exhibited by the client (gRPC over HTTP/2).
pub(super) const GRPC_TIMEOUT_HEADER: &str = "grpc-timeout";

/// Metadata, the values of which are not written in the log; `*-bin` is always hidden.
pub(super) const SENSITIVE_METADATA: &[&str] = &["authorization", "proxy-authorization", "cookie", "x-api-key"];

/// The suffix of binary gRPC-metadata.
pub(super) const BINARY_METADATA_SUFFIX: &str = "-bin";

/// Replace the hidden value.
pub(super) const MASKED_VALUE: &str = "***";

/// Replace a value that is not an ASCII string.
pub(super) const NON_ASCII_VALUE: &str = "<non-ascii>";

/// Method tag for paths that are not in the server: do not let the client inflate cardinality.
#[cfg(feature = "metrics")]
pub(super) const UNKNOWN_METHOD: &str = "unknown";
