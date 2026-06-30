use async_trait::async_trait;
use claude_code_rs::tools::{
    ArtifactStore, PermissionPolicy, Tool, ToolAccess, ToolError, ToolExecutionOutcome,
    ToolExecutionRequest, ToolExecutor, ToolOutput, ToolRegistry, ToolResultStatus, ToolSpec,
    WorkspaceGrant,
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tempfile::tempdir;

struct LongReadTool {
    executed: Arc<AtomicBool>,
}

#[async_trait]
impl Tool for LongReadTool {
    fn name(&self) -> &str {
        "long_read"
    }

    fn description(&self) -> &str {
        "Return a long multiline result"
    }

    fn input_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "required": ["query"],
            "properties": {"query": {"type": "string"}}
        })
    }

    fn access(&self) -> ToolAccess {
        ToolAccess::ReadOnly
    }

    fn spec(&self) -> ToolSpec {
        let mut spec = ToolSpec::compat(self.name(), self.description(), self.input_schema());
        spec.access = ToolAccess::ReadOnly;
        spec.max_result_chars = 12;
        spec
    }

    async fn execute(&self, _input: serde_json::Value) -> Result<ToolOutput, ToolError> {
        self.executed.store(true, Ordering::SeqCst);
        Ok(ToolOutput {
            output_type: "text".into(),
            content: "line one\nline two\nline three".into(),
            metadata: HashMap::new(),
        })
    }
}

fn executor<'a>(
    registry: &'a ToolRegistry,
    policy: &'a PermissionPolicy,
    workspace: WorkspaceGrant,
    artifacts: ArtifactStore,
) -> ToolExecutor<'a> {
    ToolExecutor::new(registry, policy, workspace, artifacts)
}

#[tokio::test]
async fn executor_validates_input_before_running_the_tool() {
    let root = tempdir().unwrap();
    let executed = Arc::new(AtomicBool::new(false));
    let mut registry = ToolRegistry::empty();
    registry
        .try_register(Box::new(LongReadTool {
            executed: executed.clone(),
        }))
        .unwrap();
    let policy = PermissionPolicy::default();
    let result = executor(
        &registry,
        &policy,
        WorkspaceGrant::new(root.path()).unwrap(),
        ArtifactStore::new(root.path().join("artifacts")).unwrap(),
    )
    .execute(ToolExecutionRequest::new(
        "run-1",
        "call-1",
        "long_read",
        json!({}),
    ))
    .await;

    let ToolExecutionOutcome::Completed(result) = result else {
        panic!("invalid input must be a completed error result")
    };
    assert_eq!(result.status, ToolResultStatus::Error);
    assert_eq!(result.error_code.as_deref(), Some("invalid_tool_input"));
    assert!(!executed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn oversized_output_keeps_newlines_and_is_recoverable_as_an_artifact() {
    let root = tempdir().unwrap();
    let mut registry = ToolRegistry::empty();
    registry
        .try_register(Box::new(LongReadTool {
            executed: Arc::new(AtomicBool::new(false)),
        }))
        .unwrap();
    let policy = PermissionPolicy::default();
    let artifacts = ArtifactStore::new(root.path().join("artifacts")).unwrap();
    let result = executor(
        &registry,
        &policy,
        WorkspaceGrant::new(root.path()).unwrap(),
        artifacts.clone(),
    )
    .execute(ToolExecutionRequest::new(
        "run-1",
        "call-1",
        "long_read",
        json!({"query": "all"}),
    ))
    .await;

    let ToolExecutionOutcome::Completed(result) = result else {
        panic!("read tool should complete")
    };
    assert_eq!(result.status, ToolResultStatus::Success);
    assert!(result.model_text.contains('\n'));
    assert!(result.model_text.chars().count() <= 12);
    let artifact = result.artifacts.first().expect("oversized result artifact");
    assert_eq!(
        artifacts.read(artifact).unwrap(),
        "line one\nline two\nline three"
    );
}

#[tokio::test]
async fn write_tools_suspend_as_pending_approval_before_execution() {
    let root = tempdir().unwrap();
    let executed = Arc::new(AtomicBool::new(false));
    let mut registry = ToolRegistry::empty();
    let tool = LongReadTool {
        executed: executed.clone(),
    };
    // The adapter below makes the otherwise identical fixture a write tool.
    struct WriteAdapter(LongReadTool);
    #[async_trait]
    impl Tool for WriteAdapter {
        fn name(&self) -> &str {
            "long_write"
        }
        fn description(&self) -> &str {
            self.0.description()
        }
        fn input_schema(&self) -> serde_json::Value {
            self.0.input_schema()
        }
        fn access(&self) -> ToolAccess {
            ToolAccess::Write
        }
        async fn execute(&self, input: serde_json::Value) -> Result<ToolOutput, ToolError> {
            self.0.execute(input).await
        }
    }
    registry.try_register(Box::new(WriteAdapter(tool))).unwrap();
    let policy = PermissionPolicy::default();
    let outcome = executor(
        &registry,
        &policy,
        WorkspaceGrant::new(root.path()).unwrap(),
        ArtifactStore::new(root.path().join("artifacts")).unwrap(),
    )
    .execute(ToolExecutionRequest::new(
        "run-2",
        "call-2",
        "long_write",
        json!({"query": "change"}),
    ))
    .await;

    let ToolExecutionOutcome::AwaitingApproval(pending) = outcome else {
        panic!("default write must await approval")
    };
    assert_eq!(pending.tool_call_id, "call-2");
    assert!(!executed.load(Ordering::SeqCst));
}
