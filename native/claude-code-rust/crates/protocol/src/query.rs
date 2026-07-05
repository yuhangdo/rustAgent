use std::path::PathBuf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::{
    AgentError, ApprovalRequest, Message, RunEvent, RunId, RunOutcome, SessionId,
    TerminationReason, Usage,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryCommand {
    pub session_id: SessionId,
    pub run_id: RunId,
    pub input: Message,
    pub model: String,
    pub workspace_root: PathBuf,
    pub max_iterations: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum QueryEvent {
    Run(RunEvent),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum QueryOutcome {
    Completed {
        answer: String,
        reasoning: Option<String>,
        usage: Usage,
        termination: TerminationReason,
    },
    Suspended {
        approval: ApprovalRequest,
    },
    Cancelled,
    Failed {
        error: AgentError,
    },
}

impl From<RunOutcome> for QueryOutcome {
    fn from(outcome: RunOutcome) -> Self {
        match outcome {
            RunOutcome::Completed {
                answer,
                reasoning,
                usage,
                termination,
            } => Self::Completed {
                answer,
                reasoning,
                usage,
                termination,
            },
            RunOutcome::AwaitingApproval { approval } => Self::Suspended { approval },
            RunOutcome::Cancelled => Self::Cancelled,
            RunOutcome::Failed { error } => Self::Failed { error },
        }
    }
}

#[async_trait]
pub trait QueryEventSink: Send + Sync {
    async fn emit(&self, event: QueryEvent);
}

pub trait Cancellation: Send + Sync {
    fn is_cancelled(&self) -> bool;
}
