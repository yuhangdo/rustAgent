use std::sync::Arc;
use std::time::Duration;

use agent_protocol::{RunId, ToolCallId, ToolError, ToolResultStatus};
use agent_tool_kernel::{
    ArtifactPort, ArtifactWrite, AuthorizationInput, PolicyDecision, Tool, ToolAuthorizer,
    ToolExecutionContext, ToolExecutionOutcome, ToolExecutionRequest, ToolExecutor, ToolOutput,
    ToolRegistry, ToolSpec, WorkspaceGrant,
};
use async_trait::async_trait;
use serde_json::json;

struct EchoTool;

#[async_trait]
impl Tool for EchoTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read_only(
            "echo",
            "echo input",
            json!({
                "type": "object",
                "required": ["text"],
                "properties": {"text": {"type": "string"}}
            }),
        )
        .with_alias("say")
    }

    async fn execute(
        &self,
        input: serde_json::Value,
        _context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::text(input["text"].as_str().unwrap()))
    }
}

struct FixedAuthorizer(PolicyDecision);

impl ToolAuthorizer for FixedAuthorizer {
    fn evaluate(&self, _input: &AuthorizationInput) -> PolicyDecision {
        self.0
    }
}

struct FakeArtifacts;

#[async_trait]
impl ArtifactPort for FakeArtifacts {
    async fn store(
        &self,
        artifact: ArtifactWrite,
    ) -> Result<agent_protocol::ArtifactRef, ToolError> {
        Ok(agent_protocol::ArtifactRef {
            id: "artifact-1".into(),
            relative_path: artifact.suggested_name,
            byte_size: artifact.bytes.len() as u64,
            sha256: "fake-sha".into(),
            media_type: artifact.media_type,
        })
    }
}

#[test]
fn registry_resolves_aliases_and_rejects_collisions() {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool)).unwrap();
    assert_eq!(registry.get("say").unwrap().spec().name, "echo");
    assert!(registry.register(Arc::new(EchoTool)).is_err());
}

#[test]
fn workspace_rejects_parent_and_absolute_escape() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let grant = WorkspaceGrant::new(root.path()).unwrap();

    assert!(grant.resolve_write("../escape.txt").is_err());
    assert!(grant
        .resolve_write(outside.path().join("escape.txt"))
        .is_err());
}

#[tokio::test]
async fn executor_validates_and_can_suspend_for_approval() {
    let root = tempfile::tempdir().unwrap();
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool)).unwrap();
    let executor = ToolExecutor::new(
        Arc::new(registry),
        Arc::new(FixedAuthorizer(PolicyDecision::Ask)),
        WorkspaceGrant::new(root.path()).unwrap(),
    )
    .with_timeout(Duration::from_secs(1));
    let request = ToolExecutionRequest::new(
        RunId::new("run"),
        ToolCallId::new("call"),
        "say",
        json!({"text": "hello"}),
    );

    assert!(matches!(
        executor.execute(request).await,
        ToolExecutionOutcome::AwaitingApproval(_)
    ));
}

#[tokio::test]
async fn tool_errors_are_results_not_runtime_errors() {
    let root = tempfile::tempdir().unwrap();
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool)).unwrap();
    let executor = ToolExecutor::new(
        Arc::new(registry),
        Arc::new(FixedAuthorizer(PolicyDecision::Allow)),
        WorkspaceGrant::new(root.path()).unwrap(),
    );
    let request = ToolExecutionRequest::new(
        RunId::new("run"),
        ToolCallId::new("call"),
        "echo",
        json!({}),
    );

    let ToolExecutionOutcome::Completed(result) = executor.execute(request).await else {
        panic!("validation failure must complete with a tool result");
    };
    assert_eq!(result.status, ToolResultStatus::Error);
    assert_eq!(
        result.error_code.as_deref(),
        Some("missing_required_property")
    );
}

#[tokio::test]
async fn oversized_output_is_recoverable_as_an_artifact() {
    let root = tempfile::tempdir().unwrap();
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool)).unwrap();
    let mut spec = registry.get("echo").unwrap().spec();
    spec.max_result_chars = 8;
    struct LargeTool(ToolSpec);
    #[async_trait]
    impl Tool for LargeTool {
        fn spec(&self) -> ToolSpec {
            self.0.clone()
        }
        async fn execute(
            &self,
            _input: serde_json::Value,
            _context: &ToolExecutionContext,
        ) -> Result<ToolOutput, ToolError> {
            Ok(ToolOutput::text("a very large tool output"))
        }
    }
    let mut large_registry = ToolRegistry::new();
    large_registry.register(Arc::new(LargeTool(spec))).unwrap();
    let executor = ToolExecutor::new(
        Arc::new(large_registry),
        Arc::new(FixedAuthorizer(PolicyDecision::Allow)),
        WorkspaceGrant::new(root.path()).unwrap(),
    )
    .with_artifact_port(Arc::new(FakeArtifacts));

    let ToolExecutionOutcome::Completed(result) = executor
        .execute(ToolExecutionRequest::new(
            RunId::new("run"),
            ToolCallId::new("call"),
            "echo",
            json!({"text": "ignored"}),
        ))
        .await
    else {
        panic!()
    };
    assert_eq!(result.artifacts.len(), 1);
    assert!(result.output.contains("artifact-1"));
}
