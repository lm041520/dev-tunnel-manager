use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

/// Describes a high-impact (L3) operation requiring explicit user confirmation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub action: String,
    pub target: String,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApprovalDecision {
    Approved,
    Rejected,
}

/// Pluggable confirmation gate decoupled from UI/IPC transport.
/// Implementations may prompt via GUI modal, CLI stdin, or mock responses in tests.
pub trait ApprovalGate: Send + Sync {
    fn request_approval(
        &self,
        req: ApprovalRequest,
    ) -> Pin<Box<dyn Future<Output = ApprovalDecision> + Send + '_>>;
}
