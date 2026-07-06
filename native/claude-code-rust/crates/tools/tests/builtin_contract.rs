use std::sync::Arc;

use agent_protocol::{Cancellation, RunId, ToolCallId};
use agent_tool_kernel::{ArtifactPort, ArtifactWrite, ToolExecutionContext, WorkspaceGrant};
use agent_tools::{builtin_registry, FileReadTool, FileWriteTool, FilesystemArtifactStore};
use serde_json::json;

struct Active;
impl Cancellation for Active {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn context(root: &std::path::Path) -> ToolExecutionContext {
    ToolExecutionContext {
        run_id: RunId::new("run"),
        tool_call_id: ToolCallId::new("call"),
        workspace: WorkspaceGrant::new(root).unwrap(),
        cancellation: Arc::new(Active),
    }
}

#[test]
fn builtin_registry_has_the_stable_core_tool_names() {
    let registry = builtin_registry().unwrap();
    let names = registry
        .specs()
        .into_iter()
        .map(|spec| spec.name)
        .collect::<Vec<_>>();

    for expected in [
        "execute_command",
        "file_edit",
        "file_read",
        "file_write",
        "git",
        "list_files",
        "note",
        "plan",
        "search",
        "task",
    ] {
        assert!(names.contains(&expected.to_string()), "missing {expected}");
    }
}

#[tokio::test]
async fn file_tools_use_the_injected_workspace_grant() {
    use agent_tool_kernel::Tool;

    let root = tempfile::tempdir().unwrap();
    FileWriteTool
        .execute(
            json!({"path": "nested/hello.txt", "content": "hello"}),
            &context(root.path()),
        )
        .await
        .unwrap();
    let output = FileReadTool
        .execute(json!({"path": "nested/hello.txt"}), &context(root.path()))
        .await
        .unwrap();

    assert_eq!(output.content, "hello");
    assert!(FileReadTool
        .execute(json!({"path": "../outside.txt"}), &context(root.path()))
        .await
        .is_err());
}

#[tokio::test]
async fn filesystem_artifacts_are_atomic_and_workspace_scoped() {
    let root = tempfile::tempdir().unwrap();
    let store = FilesystemArtifactStore::new(WorkspaceGrant::new(root.path()).unwrap());
    let artifact = store
        .store(ArtifactWrite {
            run_id: RunId::new("run"),
            tool_call_id: ToolCallId::new("call"),
            suggested_name: "output.txt".into(),
            media_type: "text/plain".into(),
            bytes: b"hello".to_vec(),
        })
        .await
        .unwrap();

    assert_eq!(
        std::fs::read(root.path().join(&artifact.relative_path)).unwrap(),
        b"hello"
    );
    assert_eq!(artifact.byte_size, 5);
    assert!(!artifact.sha256.is_empty());
}
