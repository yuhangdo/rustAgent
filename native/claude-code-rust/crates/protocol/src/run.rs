use std::path::PathBuf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::{
    AgentError, ApprovalRequest, MemoryEvidence, Message, ModelEvent, RunId, SessionId,
    ToolResultMessage, Usage,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminationReason {
    FinalAnswer,
    QuickPathAnswer,
    PlanAwaitingApproval,
    StepLimit,
    ContextBlocked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRequest {
    pub session_id: SessionId,
    pub run_id: RunId,
    pub model: String,
    pub workspace_root: PathBuf,
    pub history: Vec<Message>,
    #[serde(default)]
    pub memory: Vec<MemoryEvidence>,
    pub max_iterations: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum RunEvent {
    Started { run_id: RunId },
    Model(ModelEvent),
    ToolCompleted(ToolResultMessage),
    ApprovalRequested(ApprovalRequest),
    Completed { termination: TerminationReason },
    Cancelled,
    Failed { error: AgentError },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RunOutcome {
    Completed {
        answer: String,
        reasoning: Option<String>,
        usage: Usage,
        termination: TerminationReason,
    },
    AwaitingApproval {
        approval: ApprovalRequest,
    },
    Cancelled,
    Failed {
        error: AgentError,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ExternalRuntimeEvent {
    Message(Message),
    Wake,
}

#[async_trait]
pub trait RunEventSink: Send + Sync {
    async fn emit(&self, event: RunEvent);
}

#[async_trait]
pub trait AgentRunner: Send + Sync {
    async fn run(&self, request: RunRequest) -> RunOutcome;
}

#[async_trait]
pub trait RuntimeFactory: Send + Sync {
    async fn create(&self, profile: &str) -> Result<Box<dyn AgentRunner>, AgentError>;
}

#[async_trait]
pub trait RuntimeMailbox: Send + Sync {
    async fn drain(&self) -> Result<Vec<ExternalRuntimeEvent>, AgentError>;
}
