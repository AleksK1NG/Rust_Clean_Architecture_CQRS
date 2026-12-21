//! gRPC response code.

use http::HeaderMap;
use tonic::Code;

use crate::grpc_interceptors::constants::GRPC_STATUS_HEADER;

/// gRPC code from `grpc-status`; no header is `OK`.
pub(in crate::grpc_interceptors) fn parse_grpc_code(response_headers: &HeaderMap) -> Code {
    response_headers
        .get(GRPC_STATUS_HEADER)
        .and_then(|status_header| status_header.to_str().ok())
        .and_then(|status_header| status_header.parse::<i32>().ok())
        .map_or(Code::Ok, Code::from)
}
