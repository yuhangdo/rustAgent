//! Provider-independent domain types and ports shared by the agent workspace.
//!
//! This crate is the bottom of the dependency graph. It contains vocabulary and
//! ports only; it performs no network, filesystem, process, or UI work.

mod error;
mod ids;
mod memory;
mod message;
mod model;
mod query;
mod run;
mod tool;

pub use error::{AgentError, ContextError, GatewayError, ProtocolError, StoreError, ToolError};
pub use ids::{ApprovalId, RunId, SessionId, ToolCallId, TurnId};
pub use memory::MemoryEvidence;
pub use message::{Message, MessageRole};
pub use model::{
    provider_kind_for_base_url, FinishReason, ModelEvent, ModelEventStream, ModelGateway,
    ModelProfile, ModelRequest, ModelToolCall, ProviderKind, ToolDefinition, Usage,
};
pub use query::{Cancellation, QueryCommand, QueryEvent, QueryEventSink, QueryOutcome};
pub use run::{
    AgentRunner, ExternalRuntimeEvent, RunEvent, RunEventSink, RunOutcome, RunRequest,
    RuntimeFactory, RuntimeMailbox, TerminationReason,
};
pub use tool::{
    ApprovalDecision, ApprovalRequest, ArtifactRef, ToolResult, ToolResultMessage, ToolResultStatus,
};

/// Protocol schema version emitted by the refactored runtime.
pub const PROTOCOL_SCHEMA_VERSION: u32 = 2;
