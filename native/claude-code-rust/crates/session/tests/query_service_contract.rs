use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use agent_protocol::{
    AgentError, AgentRunner, ApprovalDecision, ApprovalId, ApprovalRequest, Cancellation, Message,
    MessageRole, QueryCommand, QueryEvent, QueryEventSink, QueryOutcome, RunEvent, RunEventSink,
    RunId, RunOutcome, RunRequest, SessionId, TerminationReason, ToolCallId, Usage,
};
use agent_session::{
    InMemorySessionStore, QueryService, RuntimeAssembler, SessionEvent, SessionStore,
};
use async_trait::async_trait;

struct Active;
impl Cancellation for Active {
    fn is_cancelled(&self) -> bool {
        false
    }
}

struct Sink;
#[async_trait]
impl QueryEventSink for Sink {
    async fn emit(&self, _event: QueryEvent) {}
}

struct Assembler;
struct Runner {
    events: Arc<dyn RunEventSink>,
}

#[async_trait]
impl RuntimeAssembler for Assembler {
    async fn create(
        &self,
        _command: &QueryCommand,
        events: Arc<dyn RunEventSink>,
        _cancellation: Arc<dyn Cancellation>,
    ) -> Result<Box<dyn AgentRunner>, AgentError> {
        Ok(Box::new(Runner { events }))
    }
}

#[async_trait]
impl AgentRunner for Runner {
    async fn run(&self, request: RunRequest) -> RunOutcome {
        self.events
            .emit(RunEvent::Started {
                run_id: request.run_id,
            })
            .await;
        self.events
            .emit(RunEvent::Completed {
                termination: TerminationReason::FinalAnswer,
            })
            .await;
        RunOutcome::Completed {
            answer: "done".into(),
            reasoning: None,
            usage: Usage::default(),
            termination: TerminationReason::FinalAnswer,
        }
    }
}

#[tokio::test]
async fn user_input_is_persisted_before_runtime_events() {
    let store = Arc::new(InMemorySessionStore::default());
    let service = QueryService::new(store.clone(), Arc::new(Assembler));
    let command = QueryCommand {
        session_id: SessionId::new("session"),
        run_id: RunId::new("run"),
        input: Message::new(MessageRole::User, "hello"),
        model: "fake".into(),
        workspace_root: ".".into(),
        max_iterations: 4,
    };

    let outcome = service
        .submit(command, Arc::new(Sink), Arc::new(Active))
        .await;
    assert!(matches!(outcome, QueryOutcome::Completed { answer, .. } if answer == "done"));

    let events = store.events(&SessionId::new("session")).await.unwrap();
    assert!(matches!(events[0], SessionEvent::QueryStarted { .. }));
    assert!(matches!(events[1], SessionEvent::UserMessage { .. }));
    assert!(matches!(
        events[2],
        SessionEvent::Run(RunEvent::Started { .. })
    ));
    assert!(matches!(
        events.last().unwrap(),
        SessionEvent::QueryCompleted { .. }
    ));
}

struct ApprovalAssembler {
    creates: AtomicUsize,
}

struct ApprovalRunner {
    first: bool,
    events: Arc<dyn RunEventSink>,
}

#[async_trait]
impl RuntimeAssembler for ApprovalAssembler {
    async fn create(
        &self,
        _command: &QueryCommand,
        events: Arc<dyn RunEventSink>,
        _cancellation: Arc<dyn Cancellation>,
    ) -> Result<Box<dyn AgentRunner>, AgentError> {
        Ok(Box::new(ApprovalRunner {
            first: self.creates.fetch_add(1, Ordering::SeqCst) == 0,
            events,
        }))
    }
}

#[async_trait]
impl AgentRunner for ApprovalRunner {
    async fn run(&self, request: RunRequest) -> RunOutcome {
        if self.first {
            let approval = ApprovalRequest {
                approval_id: ApprovalId::new("approval"),
                run_id: request.run_id,
                tool_call_id: ToolCallId::new("call"),
                tool_name: "write".into(),
                input: serde_json::json!({"path": "file"}),
            };
            self.events
                .emit(RunEvent::ApprovalRequested(approval.clone()))
                .await;
            RunOutcome::AwaitingApproval { approval }
        } else {
            RunOutcome::Completed {
                answer: "continued".into(),
                reasoning: None,
                usage: Usage::default(),
                termination: TerminationReason::FinalAnswer,
            }
        }
    }
}

#[tokio::test]
async fn approval_is_persisted_before_suspend_and_resolution_continues() {
    let store = Arc::new(InMemorySessionStore::default());
    let service = QueryService::new(
        store.clone(),
        Arc::new(ApprovalAssembler {
            creates: AtomicUsize::new(0),
        }),
    );
    let command = QueryCommand {
        session_id: SessionId::new("approval-session"),
        run_id: RunId::new("run"),
        input: Message::new(MessageRole::User, "write"),
        model: "fake".into(),
        workspace_root: ".".into(),
        max_iterations: 4,
    };

    assert!(matches!(
        service
            .submit(command, Arc::new(Sink), Arc::new(Active))
            .await,
        QueryOutcome::Suspended { .. }
    ));
    let suspended_events = store
        .events(&SessionId::new("approval-session"))
        .await
        .unwrap();
    assert!(suspended_events
        .iter()
        .any(|event| matches!(event, SessionEvent::Run(RunEvent::ApprovalRequested(_)))));

    let outcome = service
        .resolve_approval(
            SessionId::new("approval-session"),
            ApprovalId::new("approval"),
            ApprovalDecision::Deny,
        )
        .await;
    assert!(matches!(outcome, QueryOutcome::Completed { answer, .. } if answer == "continued"));
}
