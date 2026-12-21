//! The status of Kubernetes-samples: liveness and readiness.

use std::sync::atomic::{AtomicBool, Ordering};

/// Sample flags; exposed by the lifecycle of the application and dependency checks.
#[derive(Debug, Default)]
pub struct KubernetesProbes {
    live: AtomicBool,
    ready: AtomicBool,
}

impl KubernetesProbes {
    /// The process is alive (otherwise the K8s will restart under).
    pub fn set_live(&self, is_live: bool) {
        self.live.store(is_live, Ordering::Relaxed);
    }

    /// Instance is ready to take traffic.
    pub fn set_ready(&self, is_ready: bool) {
        self.ready.store(is_ready, Ordering::Relaxed);
    }

    /// The current value of liveness.
    pub fn is_live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }

    /// Current Readiness Value.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }
}
