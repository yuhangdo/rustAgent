use std::sync::Arc;

use agent_memory::{MemoryEpisode, MemoryScope, MemoryService, RecallQuery};
use agent_protocol::{
    AgentError, AgentRunner, ApprovalDecision, ApprovalId, ApprovalRequest, Cancellation,
    QueryCommand, QueryEvent, QueryEventSink, QueryOutcome, RunEvent, RunEventSink, RunRequest,
    SessionId, StoreError, ToolResult, ToolResultStatus,
};
use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::{replay, SessionEvent, SessionStore};

#[async_trait]
pub trait RuntimeAssembler: Send + Sync {
    async fn create(
        &self,
        command: &QueryCommand,
        events: Arc<dyn RunEventSink>,
        cancellation: Arc<dyn Cancellation>,
    ) -> Result<Box<dyn AgentRunner>, AgentError>;
}

#[async_trait]
pub trait ApprovalExecutor: Send + Sync {
    async fn execute(&self, approval: ApprovalRequest, decision: ApprovalDecision) -> ToolResult;
}

pub struct QueryService {
    store: Arc<dyn SessionStore>,
    runtime: Arc<dyn RuntimeAssembler>,
    approvals: Arc<dyn ApprovalExecutor>,
    memory: Option<Arc<dyn MemoryService>>,
}

impl QueryService {
    pub fn new(store: Arc<dyn SessionStore>, runtime: Arc<dyn RuntimeAssembler>) -> Self {
        Self {
            store,
            runtime,
            approvals: Arc::new(DefaultApprovalExecutor),
            memory: None,
        }
    }

    pub fn with_approval_executor(mut self, approvals: Arc<dyn ApprovalExecutor>) -> Self {
        self.approvals = approvals;
        self
    }

    pub fn with_memory(mut self, memory: Arc<dyn MemoryService>) -> Self {
        self.memory = Some(memory);
        self
    }

    pub async fn submit(
        &self,
        command: QueryCommand,
        event_sink: Arc<dyn QueryEventSink>,
        cancellation: Arc<dyn Cancellation>,
    ) -> QueryOutcome {
        if let Err(error) = self
            .store
            .append(
                &command.session_id,
                SessionEvent::QueryStarted {
                    command: command.clone(),
                },
            )
            .await
        {
            return QueryOutcome::Failed { error };
        }
        if let Err(error) = self
            .store
            .append(
                &command.session_id,
                SessionEvent::UserMessage {
                    message: command.input.clone(),
                },
            )
            .await
        {
            return QueryOutcome::Failed { error };
        }
        self.run_persisted(&command, event_sink, cancellation).await
    }

    pub async fn resolve_approval(
        &self,
        session_id: SessionId,
        approval_id: ApprovalId,
        decision: ApprovalDecision,
    ) -> QueryOutcome {
        self.resolve_approval_with(
            session_id,
            approval_id,
            decision,
            Arc::new(NoopQueryEventSink),
            Arc::new(NeverCancelled),
        )
        .await
    }

    pub async fn resolve_approval_with(
        &self,
        session_id: SessionId,
        approval_id: ApprovalId,
        decision: ApprovalDecision,
        event_sink: Arc<dyn QueryEventSink>,
        cancellation: Arc<dyn Cancellation>,
    ) -> QueryOutcome {
        let events = match self.store.events(&session_id).await {
            Ok(events) => events,
            Err(error) => return QueryOutcome::Failed { error },
        };
        let snapshot = replay(&events);
        let Some(approval) = snapshot.pending_approvals.get(&approval_id).cloned() else {
            return QueryOutcome::Failed {
                error: StoreError::new("approval_not_found", approval_id.to_string()).into(),
            };
        };
        let Some(command) = snapshot.last_command else {
            return QueryOutcome::Failed {
                error: StoreError::new("query_not_found", session_id.to_string()).into(),
            };
        };
        if let Err(error) = self
            .store
            .append(
                &session_id,
                SessionEvent::ApprovalResolved {
                    approval_id,
                    decision,
                },
            )
            .await
        {
            return QueryOutcome::Failed { error };
        }
        let result = self.approvals.execute(approval, decision).await;
        if let Err(error) = self
            .store
            .append(
                &session_id,
                SessionEvent::Run(RunEvent::ToolCompleted(result)),
            )
            .await
        {
            return QueryOutcome::Failed { error };
        }
        self.run_persisted(&command, event_sink, cancellation).await
    }

    async fn run_persisted(
        &self,
        command: &QueryCommand,
        event_sink: Arc<dyn QueryEventSink>,
        cancellation: Arc<dyn Cancellation>,
    ) -> QueryOutcome {
        let history = match self.store.events(&command.session_id).await {
            Ok(events) => replay(&events).messages,
            Err(error) => return QueryOutcome::Failed { error },
        };
        let run_events = Arc::new(PersistingRunEventSink {
            store: self.store.clone(),
            session_id: command.session_id.clone(),
            downstream: event_sink,
            error: Mutex::new(None),
        });
        let runner = match self
            .runtime
            .create(command, run_events.clone(), cancellation)
            .await
        {
            Ok(runner) => runner,
            Err(error) => return self.finish(command, QueryOutcome::Failed { error }).await,
        };
        let memory = self.recall_memory(command).await;
        let outcome = runner
            .run(RunRequest {
                session_id: command.session_id.clone(),
                run_id: command.run_id.clone(),
                model: command.model.clone(),
                workspace_root: command.workspace_root.clone(),
                history,
                memory,
                max_iterations: command.max_iterations,
            })
            .await;
        if let Some(error) = run_events.take_error().await {
            return self.finish(command, QueryOutcome::Failed { error }).await;
        }
        let outcome = self.finish(command, outcome.into()).await;
        self.append_terminal_episode(command, &outcome).await;
        outcome
    }

    async fn finish(&self, command: &QueryCommand, outcome: QueryOutcome) -> QueryOutcome {
        match self
            .store
            .append(
                &command.session_id,
                SessionEvent::QueryCompleted {
                    outcome: outcome.clone(),
                },
            )
            .await
        {
            Ok(()) => outcome,
            Err(error) => QueryOutcome::Failed { error },
        }
    }

    async fn recall_memory(&self, command: &QueryCommand) -> Vec<agent_protocol::MemoryEvidence> {
        let Some(memory) = &self.memory else {
            return Vec::new();
        };
        let query =
            match RecallQuery::new(command.input.content.clone(), vec![project_scope(command)]) {
                Ok(query) => query,
                Err(_) => return Vec::new(),
            };
        match memory.recall(query).await {
            Ok(bundle) => bundle
                .evidence
                .into_iter()
                .map(agent_memory::RecallEvidence::into_protocol)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    async fn append_terminal_episode(&self, command: &QueryCommand, outcome: &QueryOutcome) {
        let Some(memory) = &self.memory else {
            return;
        };
        let payload = match outcome {
            QueryOutcome::Completed { answer, .. } => {
                format!("User:\n{}\n\nAssistant:\n{}", command.input.content, answer)
            }
            QueryOutcome::Cancelled => {
                format!("User:\n{}\n\nOutcome: cancelled", command.input.content)
            }
            QueryOutcome::Failed { error } => format!(
                "User:\n{}\n\nOutcome: failed ({error})",
                command.input.content
            ),
            QueryOutcome::Suspended { .. } => return,
        };
        let Ok(mut episode) = MemoryEpisode::new(
            project_scope(command),
            command.session_id.to_string(),
            payload,
        ) else {
            return;
        };
        episode.sources.push(format!("run:{}", command.run_id));
        let _ = memory.append_episode(episode).await;
    }
}

fn project_scope(command: &QueryCommand) -> MemoryScope {
    let root = command
        .workspace_root
        .canonicalize()
        .unwrap_or_else(|_| command.workspace_root.clone());
    MemoryScope::project(root.to_string_lossy())
}

struct DefaultApprovalExecutor;

#[async_trait]
impl ApprovalExecutor for DefaultApprovalExecutor {
    async fn execute(&self, approval: ApprovalRequest, decision: ApprovalDecision) -> ToolResult {
        match decision {
            ApprovalDecision::Deny => ToolResult::error(
                approval.tool_call_id,
                approval.tool_name,
                ToolResultStatus::Denied,
                "permission_denied",
                "tool execution denied by user",
            ),
            ApprovalDecision::Allow => ToolResult::error(
                approval.tool_call_id,
                approval.tool_name,
                ToolResultStatus::Error,
                "approval_executor_not_configured",
                "the application did not configure approved tool execution",
            ),
        }
    }
}

struct PersistingRunEventSink {
    store: Arc<dyn SessionStore>,
    session_id: SessionId,
    downstream: Arc<dyn QueryEventSink>,
    error: Mutex<Option<AgentError>>,
}

impl PersistingRunEventSink {
    async fn take_error(&self) -> Option<AgentError> {
        self.error.lock().await.take()
    }
}

#[async_trait]
impl RunEventSink for PersistingRunEventSink {
    async fn emit(&self, event: RunEvent) {
        if let Err(error) = self
            .store
            .append(&self.session_id, SessionEvent::Run(event.clone()))
            .await
        {
            let mut slot = self.error.lock().await;
            slot.get_or_insert(error);
            return;
        }
        self.downstream.emit(QueryEvent::Run(event)).await;
    }
}

struct NoopQueryEventSink;

#[async_trait]
impl QueryEventSink for NoopQueryEventSink {
    async fn emit(&self, _event: QueryEvent) {}
}

struct NeverCancelled;
impl Cancellation for NeverCancelled {
    fn is_cancelled(&self) -> bool {
        false
    }
}
