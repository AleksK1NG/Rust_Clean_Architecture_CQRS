//! Metadata request for access log.

use std::fmt::Write;

use http::HeaderMap;

use crate::grpc_interceptors::constants::{BINARY_METADATA_SUFFIX, MASKED_VALUE, NON_ASCII_VALUE, SENSITIVE_METADATA};

/// Metadata as `name=value, name=value`; sensitive values and `*-bin` replaced by `***`.
pub(in crate::grpc_interceptors) fn format_metadata(metadata_headers: &HeaderMap) -> String {
    let mut metadata = String::with_capacity(metadata_headers.len() * 32);

    for (raw_header_name, raw_header_value) in metadata_headers {
        let header_name = raw_header_name.as_str();

        // Mask credentials and binary metadata before formatting the access log.
        let display_header_value = if SENSITIVE_METADATA.contains(&header_name) || header_name.ends_with(BINARY_METADATA_SUFFIX) {
            MASKED_VALUE
        } else {
            raw_header_value.to_str().unwrap_or(NON_ASCII_VALUE)
        };

        if !metadata.is_empty() {
            metadata.push_str(", ");
        }
        // The String record doesn't fall.
        let _ = write!(metadata, "{header_name}={display_header_value}");
    }

    metadata
}
