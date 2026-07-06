use std::sync::Arc;

use agent_memory::{MemoryEpisode, MemoryId, MemoryScope, MemoryService, SqliteMemoryStore};
use agent_protocol::{Cancellation, RunId, ToolCallId};
use agent_tool_kernel::{ToolAccess, ToolExecutionContext, WorkspaceGrant};
use agent_tools::register_memory_tools;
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

#[tokio::test]
async fn memory_tools_register_with_correct_access_and_share_the_store() {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteMemoryStore::open(root.path().join("memory.db")).unwrap());
    let mut registry = agent_tools::builtin_registry().unwrap();
    register_memory_tools(&mut registry, store.clone()).unwrap();

    let specs = registry.specs();
    for name in [
        "memory_forget",
        "memory_get",
        "memory_search",
        "memory_write",
    ] {
        assert!(specs.iter().any(|spec| spec.name == name), "missing {name}");
    }
    assert_eq!(
        registry.get("memory_search").unwrap().spec().access,
        ToolAccess::ReadOnly
    );
    assert_eq!(
        registry.get("memory_get").unwrap().spec().access,
        ToolAccess::ReadOnly
    );
    assert_eq!(
        registry.get("memory_write").unwrap().spec().access,
        ToolAccess::Write
    );
    assert_eq!(
        registry.get("memory_forget").unwrap().spec().access,
        ToolAccess::Write
    );

    let written = registry
        .get("memory_write")
        .unwrap()
        .execute(
            json!({
                "scope_kind": "project",
                "scope_key": "demo",
                "kind": "preference",
                "content": "Use concise commit messages",
                "confidence": 0.95,
                "importance": 0.8,
                "tags": ["git"],
                "sources": ["user:turn-1"]
            }),
            &context(root.path()),
        )
        .await
        .unwrap();
    let id = written.data.unwrap()["id"].as_str().unwrap().to_string();
    store
        .append_episode(
            MemoryEpisode::new(
                MemoryScope::project("demo"),
                "session-1",
                "Earlier we agreed on concise commit messages",
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let searched = registry
        .get("memory_search")
        .unwrap()
        .execute(
            json!({"query": "commit messages", "scope_kind": "project", "scope_key": "demo"}),
            &context(root.path()),
        )
        .await
        .unwrap();
    let searched = searched.data.unwrap();
    assert_eq!(searched["evidence"][0]["id"], id);
    assert_eq!(searched["episodes"][0]["session_id"], "session-1");

    let fetched = registry
        .get("memory_get")
        .unwrap()
        .execute(json!({"id": id}), &context(root.path()))
        .await
        .unwrap();
    assert_eq!(
        fetched.data.unwrap()["content"],
        "Use concise commit messages"
    );

    registry
        .get("memory_forget")
        .unwrap()
        .execute(
            json!({"id": id, "reason": "user requested deletion"}),
            &context(root.path()),
        )
        .await
        .unwrap();
    assert_eq!(
        store.get(&MemoryId::new(id)).await.unwrap().unwrap().status,
        agent_memory::MemoryStatus::Forgotten
    );
}

#[tokio::test]
async fn memory_tools_reject_invalid_enums_and_secret_payloads() {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteMemoryStore::open(root.path().join("memory.db")).unwrap());
    let mut registry = agent_tools::builtin_registry().unwrap();
    register_memory_tools(&mut registry, store).unwrap();

    let tool = registry.get("memory_write").unwrap();
    assert!(tool
        .execute(
            json!({"scope_kind": "world", "scope_key": "demo", "kind": "fact", "content": "safe"}),
            &context(root.path()),
        )
        .await
        .is_err());
    assert!(tool
        .execute(
            json!({"scope_kind": "project", "scope_key": "demo", "kind": "fact", "content": "API_KEY=secret"}),
            &context(root.path()),
        )
        .await
        .is_err());
}
