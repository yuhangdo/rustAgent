use std::collections::BTreeMap;

use agent_protocol::{
    ApprovalId, ApprovalRequest, Message, MessageRole, ModelEvent, QueryCommand, QueryOutcome,
    RunEvent,
};
use serde::{Deserialize, Serialize};

pub const SESSION_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum SessionEvent {
    QueryStarted {
        command: QueryCommand,
    },
    UserMessage {
        message: Message,
    },
    Run(RunEvent),
    ApprovalResolved {
        approval_id: ApprovalId,
        decision: agent_protocol::ApprovalDecision,
    },
    QueryCompleted {
        outcome: QueryOutcome,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptEnvelope {
    pub schema_version: u32,
    pub sequence: u64,
    pub event: SessionEvent,
}

#[derive(Debug, Clone, Default)]
pub struct SessionSnapshot {
    pub messages: Vec<Message>,
    pub pending_approvals: BTreeMap<ApprovalId, ApprovalRequest>,
    pub last_command: Option<QueryCommand>,
    pub last_outcome: Option<QueryOutcome>,
}

pub fn replay(events: &[SessionEvent]) -> SessionSnapshot {
    let mut snapshot = SessionSnapshot::default();
    for event in events {
        match event {
            SessionEvent::QueryStarted { command } => snapshot.last_command = Some(command.clone()),
            SessionEvent::UserMessage { message } => snapshot.messages.push(message.clone()),
            SessionEvent::Run(RunEvent::ToolCompleted(result)) => snapshot.messages.push(Message {
                role: MessageRole::Tool,
                content: result.output.clone(),
                reasoning: None,
                tool_calls: Vec::new(),
                tool_call_id: Some(result.tool_call_id.clone()),
            }),
            SessionEvent::Run(RunEvent::Model(ModelEvent::ToolCall(call))) => {
                snapshot.messages.push(Message {
                    role: MessageRole::Assistant,
                    content: String::new(),
                    reasoning: None,
                    tool_calls: vec![call.clone()],
                    tool_call_id: None,
                });
            }
            SessionEvent::Run(RunEvent::ApprovalRequested(approval)) => {
                snapshot
                    .pending_approvals
                    .insert(approval.approval_id.clone(), approval.clone());
            }
            SessionEvent::ApprovalResolved { approval_id, .. } => {
                snapshot.pending_approvals.remove(approval_id);
            }
            SessionEvent::QueryCompleted { outcome } => {
                snapshot.last_outcome = Some(outcome.clone());
                if let QueryOutcome::Completed {
                    answer, reasoning, ..
                } = outcome
                {
                    snapshot.messages.push(Message {
                        role: MessageRole::Assistant,
                        content: answer.clone(),
                        reasoning: reasoning.clone(),
                        tool_calls: Vec::new(),
                        tool_call_id: None,
                    });
                }
            }
            SessionEvent::Run(_) => {}
        }
    }
    snapshot
}
