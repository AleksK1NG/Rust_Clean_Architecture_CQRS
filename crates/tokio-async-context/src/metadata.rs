//! Optional request metadata stored as ordinary typed values.
use crate::{AsyncContext, ContextBuilder, current};
use std::sync::Arc;
use uuid::Uuid;

struct RequestId(Uuid);
struct UserId(Uuid);
struct TenantId(Uuid);
struct TraceId(Arc<str>);

impl AsyncContext {
    /// Start a root with an explicit request ID.
    #[must_use]
    pub fn from_request_id(request_id: Uuid) -> Self {
        Self::builder().request_id(request_id).build()
    }

    /// The caller-provided ID or the nil UUID when absent.
    pub fn request_id(&self) -> Uuid {
        self.get::<RequestId>().map_or_else(Uuid::nil, |request_id| request_id.0)
    }

    /// Trace ID, empty if absent.
    pub fn trace_id(&self) -> Arc<str> {
        self.get::<TraceId>().map_or_else(|| Arc::from(""), |trace_id| Arc::clone(&trace_id.0))
    }

    /// Authenticated user on this level.
    pub fn user_id(&self) -> Option<Uuid> {
        self.get::<UserId>().map(|user_id| user_id.0)
    }

    /// Tenant on this level.
    pub fn tenant_id(&self) -> Option<Uuid> {
        self.get::<TenantId>().map(|tenant_id| tenant_id.0)
    }

    /// Replace the request ID on this level.
    pub fn set_request_id(&self, request_id: Uuid) {
        self.insert(RequestId(request_id));
    }

    /// Create a snapshot with the supplied trace_id.
    #[must_use]
    pub fn with_trace_id(&self, trace_id: impl Into<Arc<str>>) -> Self {
        self.with(TraceId(trace_id.into()))
    }

    /// Set trace_id on this level.
    pub fn set_trace_id(&self, trace_id: impl Into<Arc<str>>) {
        self.insert(TraceId(trace_id.into()));
    }

    /// Create a snapshot with the supplied user_id.
    #[must_use]
    pub fn with_user_id(&self, user_id: Uuid) -> Self {
        self.with(UserId(user_id))
    }

    /// Set user_id on this level.
    pub fn set_user_id(&self, user_id: Uuid) {
        self.insert(UserId(user_id));
    }

    /// Create a snapshot with the supplied tenant_id.
    #[must_use]
    pub fn with_tenant_id(&self, tenant_id: Uuid) -> Self {
        self.with(TenantId(tenant_id))
    }

    /// Set tenant_id on this level.
    pub fn set_tenant_id(&self, tenant_id: Uuid) {
        self.insert(TenantId(tenant_id));
    }
}

impl ContextBuilder {
    /// Initialize the request ID.
    pub fn request_id(self, request_id: Uuid) -> Self {
        self.with(RequestId(request_id))
    }

    /// Initialize the trace ID.
    pub fn trace_id(self, trace_id: impl Into<Arc<str>>) -> Self {
        self.with(TraceId(trace_id.into()))
    }

    /// Initialize the user ID.
    pub fn user_id(self, user_id: Uuid) -> Self {
        self.with(UserId(user_id))
    }

    /// Initialize the tenant ID.
    pub fn tenant_id(self, tenant_id: Uuid) -> Self {
        self.with(TenantId(tenant_id))
    }
}

/// Request ID, or the nil UUID when absent. Panics outside a scope.
pub fn request_id() -> Uuid {
    current().request_id()
}

/// User ID of the current level. Panics outside a scope.
pub fn user_id() -> Option<Uuid> {
    current().user_id()
}

/// Tenant ID of the current level. Panics outside a scope.
pub fn tenant_id() -> Option<Uuid> {
    current().tenant_id()
}

/// Trace ID of the current level as a `String`. Panics outside a scope.
pub fn trace_id() -> String {
    current().trace_id().to_string()
}

/// Replaces request_id on the current level. Panics outside scope.
pub fn set_request_id(request_id: Uuid) {
    current().set_request_id(request_id);
}

/// Replaces trace_id on the current level. Panics outside scope.
pub fn set_trace_id(trace_id: impl Into<Arc<str>>) {
    current().set_trace_id(trace_id);
}

/// Replaces user_id on the current level. Panics outside scope.
pub fn set_user_id(user_id: Uuid) {
    current().set_user_id(user_id);
}

/// Replaces tenant_id on the current level. Panics outside scope.
pub fn set_tenant_id(tenant_id: Uuid) {
    current().set_tenant_id(tenant_id);
}
