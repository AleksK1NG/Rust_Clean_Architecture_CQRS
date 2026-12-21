//! A request route template for spans and logs.

use axum::extract::{MatchedPath, Request};

use crate::http_layers::constants::UNMATCHED_ROUTE;

/// Rout template (`/v1/recordings/{id}`), not a specific path: low-cardinality for spans and logs.
pub(in crate::http_layers) fn matched_route(http_request: &Request) -> String {
    http_request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| UNMATCHED_ROUTE.to_owned(), |matched_path| matched_path.as_str().to_owned())
}
