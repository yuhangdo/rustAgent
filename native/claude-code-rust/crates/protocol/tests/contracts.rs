use std::pin::Pin;

use agent_protocol::{
    AgentError, Cancellation, Message, MessageRole, ModelEvent, ModelEventStream, ModelGateway,
    MemoryEvidence, ModelProfile, ModelRequest, QueryCommand, QueryEvent, QueryOutcome, RunEvent,
    RunId, RunOutcome, RunRequest, SessionId, TerminationReason, ToolCallId, TurnId, Usage,
};
use async_trait::async_trait;
use futures::{stream, Stream};

#[test]
fn ids_are_type_safe_and_serialize_transparently() {
    let session = SessionId::from("session-1");
    let run = RunId::from("run-1");

    assert_eq!(session.to_string(), "session-1");
    assert_eq!(run.as_str(), "run-1");
    assert_eq!(serde_json::to_string(&session).unwrap(), "\"session-1\"");
    assert_ne!(session.as_str(), run.as_str());
}

#[test]
fn query_and_run_contracts_use_one_domain_vocabulary() {
    let command = QueryCommand {
        session_id: SessionId::from("session-1"),
        run_id: RunId::from("run-1"),
        input: Message::new(MessageRole::User, "hello"),
        model: "sonnet".to_string(),
        workspace_root: "workspace".into(),
        max_iterations: 8,
    };
    let completed = RunOutcome::Completed {
        answer: "done".to_string(),
        reasoning: Some("checked".to_string()),
        usage: Usage::default(),
        termination: TerminationReason::FinalAnswer,
    };

    assert_eq!(command.input.text(), "hello");
    assert!(matches!(
        QueryOutcome::from(completed),
        QueryOutcome::Completed { answer, .. } if answer == "done"
    ));
    assert!(matches!(
        QueryEvent::Run(RunEvent::Started {
            run_id: RunId::from("run-1")
        }),
        QueryEvent::Run(RunEvent::Started { .. })
    ));
}

#[test]
fn run_request_carries_soft_memory_evidence() {
    let evidence = MemoryEvidence::new(
        "mem-1",
        "project:rust-agent",
        "fact",
        "Android builds require NDK 27",
    )
    .with_source("session:s1:event:e1");
    let request = RunRequest {
        session_id: SessionId::from("session-1"),
        run_id: RunId::from("run-1"),
        model: "sonnet".to_string(),
        workspace_root: "workspace".into(),
        history: vec![Message::new(MessageRole::User, "build Android")],
        memory: vec![evidence.clone()],
        max_iterations: 8,
    };

    let value = serde_json::to_value(&request).unwrap();
    assert_eq!(value["memory"][0]["id"], "mem-1");
    assert_eq!(evidence.sources, vec!["session:s1:event:e1"]);
}

struct FakeGateway;

#[async_trait]
impl ModelGateway for FakeGateway {
    fn profile(&self) -> ModelProfile {
        ModelProfile::new("fake", 32_000, 4_096)
    }

    async fn stream(&self, _request: ModelRequest) -> Result<ModelEventStream, AgentError> {
        let events: Pin<Box<dyn Stream<Item = Result<ModelEvent, AgentError>> + Send>> = Box::pin(
            stream::iter(vec![Ok(ModelEvent::TextDelta("hello".to_string()))]),
        );
        Ok(events)
    }
}

struct NeverCancelled;

impl Cancellation for NeverCancelled {
    fn is_cancelled(&self) -> bool {
        false
    }
}

#[tokio::test]
async fn gateway_and_cancellation_ports_are_adapter_independent() {
    let gateway = FakeGateway;
    let request = ModelRequest {
        run_id: RunId::from("run-1"),
        turn_id: TurnId::from("turn-1"),
        model: "fake".to_string(),
        system: "system".to_string(),
        messages: vec![Message::new(MessageRole::User, "hello")],
        tools: Vec::new(),
        max_output_tokens: 256,
        temperature: 0.0,
    };
    let stream = gateway.stream(request).await.unwrap();

    assert_eq!(gateway.profile().provider, "fake");
    assert!(!NeverCancelled.is_cancelled());
    assert_eq!(ToolCallId::from("tool-1").as_str(), "tool-1");
    drop(stream);
}
