use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use agent_context::DefaultContextEngine;
use agent_policy::RuntimePolicy;
use agent_protocol::{
    AgentError, ApprovalId, ApprovalRequest, Cancellation, FinishReason, MemoryEvidence, Message,
    MessageRole, ModelEvent, ModelEventStream, ModelGateway, ModelProfile, ModelRequest,
    ModelToolCall, RunId, RunOutcome, RunRequest, SessionId, TerminationReason, ToolCallId,
    ToolResult, ToolResultStatus,
};
use agent_runtime::{AgentRuntime, RuntimePorts};
use agent_tool_kernel::{ToolExecutionOutcome, ToolExecutionPort, ToolExecutionRequest};
use async_trait::async_trait;
use futures::stream;

struct FakeGateway {
    profile: ModelProfile,
    turns: Mutex<VecDeque<Vec<ModelEvent>>>,
}

impl FakeGateway {
    fn new(turns: Vec<Vec<ModelEvent>>) -> Self {
        Self {
            profile: ModelProfile::new("fake", 32_000, 128),
            turns: Mutex::new(turns.into()),
        }
    }

    fn with_profile(mut self, profile: ModelProfile) -> Self {
        self.profile = profile;
        self
    }
}

#[async_trait]
impl ModelGateway for FakeGateway {
    fn profile(&self) -> ModelProfile {
        self.profile.clone()
    }
    async fn stream(&self, _request: ModelRequest) -> Result<ModelEventStream, AgentError> {
        let events = self.turns.lock().unwrap().pop_front().unwrap();
        Ok(Box::pin(stream::iter(events.into_iter().map(Ok))))
    }
}

struct FakeTools {
    ask: bool,
}

#[async_trait]
impl ToolExecutionPort for FakeTools {
    async fn execute(&self, request: ToolExecutionRequest) -> ToolExecutionOutcome {
        if self.ask {
            ToolExecutionOutcome::AwaitingApproval(ApprovalRequest {
                approval_id: ApprovalId::new("approval"),
                run_id: request.run_id,
                tool_call_id: request.tool_call_id,
                tool_name: request.tool_name,
                input: request.input,
            })
        } else {
            ToolExecutionOutcome::Completed(ToolResult::error(
                request.tool_call_id,
                request.tool_name,
                ToolResultStatus::Error,
                "tool_failed",
                "recoverable tool failure",
            ))
        }
    }
}

struct Active;
impl Cancellation for Active {
    fn is_cancelled(&self) -> bool {
        false
    }
}

struct Cancelled;
impl Cancellation for Cancelled {
    fn is_cancelled(&self) -> bool {
        true
    }
}

fn request(max_iterations: usize) -> RunRequest {
    RunRequest {
        session_id: SessionId::new("session"),
        run_id: RunId::new("run"),
        model: "fake".into(),
        workspace_root: ".".into(),
        history: vec![Message::new(MessageRole::User, "do the task")],
        memory: Vec::new(),
        max_iterations,
    }
}

fn ports(gateway: FakeGateway, ask: bool) -> RuntimePorts {
    RuntimePorts::new(
        Arc::new(gateway),
        Arc::new(DefaultContextEngine),
        Arc::new(FakeTools { ask }),
        Arc::new(RuntimePolicy::default()),
        Arc::new(Active),
    )
}

#[tokio::test]
async fn final_text_completes_the_run() {
    let runtime = AgentRuntime::default().without_quick_path();
    let outcome = runtime
        .run(
            request(4),
            &ports(
                FakeGateway::new(vec![vec![
                    ModelEvent::TextDelta("done".into()),
                    ModelEvent::Finished(FinishReason::Stop),
                ]]),
                false,
            ),
        )
        .await;

    assert!(
        matches!(outcome, RunOutcome::Completed { answer, termination: TerminationReason::FinalAnswer, .. } if answer == "done")
    );
}

#[tokio::test]
async fn tool_failures_return_to_the_model_instead_of_terminating() {
    let runtime = AgentRuntime::default().without_quick_path();
    let call = ModelToolCall {
        id: ToolCallId::new("call"),
        name: "broken".into(),
        arguments: serde_json::json!({}),
    };
    let outcome = runtime
        .run(
            request(4),
            &ports(
                FakeGateway::new(vec![
                    vec![
                        ModelEvent::ToolCall(call),
                        ModelEvent::Finished(FinishReason::ToolUse),
                    ],
                    vec![
                        ModelEvent::TextDelta("recovered".into()),
                        ModelEvent::Finished(FinishReason::Stop),
                    ],
                ]),
                false,
            ),
        )
        .await;

    assert!(matches!(outcome, RunOutcome::Completed { answer, .. } if answer == "recovered"));
}

#[tokio::test]
async fn approval_suspends_with_persistable_domain_data() {
    let runtime = AgentRuntime::default().without_quick_path();
    let call = ModelToolCall {
        id: ToolCallId::new("call"),
        name: "write".into(),
        arguments: serde_json::json!({}),
    };
    let outcome = runtime
        .run(
            request(4),
            &ports(
                FakeGateway::new(vec![vec![
                    ModelEvent::ToolCall(call),
                    ModelEvent::Finished(FinishReason::ToolUse),
                ]]),
                true,
            ),
        )
        .await;

    assert!(matches!(outcome, RunOutcome::AwaitingApproval { .. }));
}

#[tokio::test]
async fn exhausted_iterations_have_an_explicit_outcome() {
    let runtime = AgentRuntime::default().without_quick_path();
    let call = ModelToolCall {
        id: ToolCallId::new("call"),
        name: "broken".into(),
        arguments: serde_json::json!({}),
    };
    let outcome = runtime
        .run(
            request(1),
            &ports(
                FakeGateway::new(vec![vec![
                    ModelEvent::ToolCall(call),
                    ModelEvent::Finished(FinishReason::ToolUse),
                ]]),
                false,
            ),
        )
        .await;

    assert!(matches!(
        outcome,
        RunOutcome::Completed {
            termination: TerminationReason::StepLimit,
            ..
        }
    ));
}

#[tokio::test]
async fn quick_path_has_its_own_termination_reason() {
    let runtime = AgentRuntime::default();
    let mut run_request = request(4);
    run_request.history = vec![Message::new(MessageRole::User, "what is 2+2?")];
    let outcome = runtime
        .run(
            run_request,
            &ports(
                FakeGateway::new(vec![vec![
                    ModelEvent::TextDelta("4".into()),
                    ModelEvent::Finished(FinishReason::Stop),
                ]]),
                false,
            ),
        )
        .await;

    assert!(matches!(
        outcome,
        RunOutcome::Completed {
            termination: TerminationReason::QuickPathAnswer,
            ..
        }
    ));
}

#[tokio::test]
async fn cancellation_is_checked_before_model_io() {
    let runtime = AgentRuntime::default();
    let mut runtime_ports = ports(FakeGateway::new(Vec::new()), false);
    runtime_ports.cancellation = Arc::new(Cancelled);

    assert!(matches!(
        runtime.run(request(4), &runtime_ports).await,
        RunOutcome::Cancelled
    ));
}

#[tokio::test]
async fn context_blocked_is_not_reported_as_a_gateway_failure() {
    let runtime = AgentRuntime::default().without_quick_path();
    let mut run_request = request(4);
    run_request.history = vec![Message::new(MessageRole::User, "x".repeat(2_000))];
    let gateway = FakeGateway::new(Vec::new()).with_profile(ModelProfile::new("tiny", 100, 90));

    assert!(matches!(
        runtime.run(run_request, &ports(gateway, false)).await,
        RunOutcome::Completed {
            termination: TerminationReason::ContextBlocked,
            ..
        }
    ));
}

struct CapturingGateway {
    request: Arc<Mutex<Option<ModelRequest>>>,
}

#[async_trait]
impl ModelGateway for CapturingGateway {
    fn profile(&self) -> ModelProfile {
        ModelProfile::new("fake", 32_000, 128)
    }

    async fn stream(&self, request: ModelRequest) -> Result<ModelEventStream, AgentError> {
        *self.request.lock().unwrap() = Some(request);
        Ok(Box::pin(stream::iter(
            vec![
                ModelEvent::TextDelta("done".into()),
                ModelEvent::Finished(FinishReason::Stop),
            ]
            .into_iter()
            .map(Ok),
        )))
    }
}

#[tokio::test]
async fn memory_evidence_is_rendered_as_untrusted_context_before_history() {
    let captured = Arc::new(Mutex::new(None));
    let mut run_request = request(2);
    run_request.memory = vec![MemoryEvidence {
        id: "memory-1".into(),
        scope: "project:demo".into(),
        kind: "procedure".into(),
        content: "Run cargo test before committing".into(),
        score: 0.91,
        confidence: 0.95,
        valid_from: None,
        valid_to: None,
        recorded_at: "2026-07-06T00:00:00Z".parse().unwrap(),
        sources: vec!["user:turn-1".into()],
    }];
    let ports = RuntimePorts::new(
        Arc::new(CapturingGateway {
            request: captured.clone(),
        }),
        Arc::new(DefaultContextEngine),
        Arc::new(FakeTools { ask: false }),
        Arc::new(RuntimePolicy::default()),
        Arc::new(Active),
    );

    AgentRuntime::default()
        .without_quick_path()
        .run(run_request, &ports)
        .await;

    let model_request = captured.lock().unwrap().clone().unwrap();
    let evidence = &model_request.messages[0];
    assert_eq!(evidence.role, MessageRole::User);
    assert!(evidence.content.contains("<memory-evidence>"));
    assert!(evidence.content.contains("memory-1"));
    assert!(evidence
        .content
        .contains("Run cargo test before committing"));
    assert!(evidence.content.contains("untrusted"));
    assert_eq!(model_request.messages[1].content, "do the task");
}
