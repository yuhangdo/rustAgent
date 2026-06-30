use claude_code_rs::query_engine::{QueryEngine, QueryRunStatus, TranscriptEvent};
use claude_code_rs::tools::{
    PendingToolApproval, PermissionDecision, PermissionRuleScope, ToolAccess,
    ToolPermissionRequest, ToolSource,
};
use serde_json::json;

fn pending() -> PendingToolApproval {
    PendingToolApproval::new(
        "run-1",
        "call-1",
        ToolPermissionRequest {
            request_id: "run-1:call-1".into(),
            tool_name: "file_write".into(),
            source: ToolSource::Builtin,
            access: ToolAccess::Write,
            paths: vec!["C:/workspace/file.txt".into()],
            command: None,
            destination: None,
        },
        json!({"path": "file.txt", "content": "hello"}),
    )
}

#[tokio::test]
async fn restart_preserves_unresolved_and_decided_approvals() {
    let root = tempfile::tempdir().unwrap();
    let engine = QueryEngine::for_tests(root.path().to_path_buf());
    let session = engine.create_session("workspace", "sonnet").await.unwrap();
    let pending = pending();
    engine
        .append_transcript_event(
            &session.session_id,
            TranscriptEvent::ToolApprovalRequested {
                pending: pending.clone(),
            },
        )
        .await
        .unwrap();

    let restarted = QueryEngine::for_tests(root.path().to_path_buf());
    let snapshot = restarted.resume_session(&session.session_id).await.unwrap();
    assert_eq!(snapshot.last_run_status, QueryRunStatus::AwaitingApproval);
    assert_eq!(snapshot.pending_approvals.len(), 1);
    assert!(snapshot.pending_approvals[0].decision.is_none());

    restarted
        .append_transcript_event(
            &session.session_id,
            TranscriptEvent::ToolApprovalDecision {
                approval_id: pending.approval_id,
                decision: PermissionDecision::Allow,
                scope: PermissionRuleScope::Once,
            },
        )
        .await
        .unwrap();
    let decided = restarted.resume_session(&session.session_id).await.unwrap();
    assert_eq!(decided.last_run_status, QueryRunStatus::Interrupted);
    assert_eq!(
        decided.pending_approvals[0].decision,
        Some(PermissionDecision::Allow)
    );
}

#[tokio::test]
async fn denial_is_persisted_as_a_normal_tool_result() {
    let root = tempfile::tempdir().unwrap();
    let engine = QueryEngine::for_tests(root.path().to_path_buf());
    let session = engine.create_session("workspace", "sonnet").await.unwrap();
    let pending = pending();
    engine
        .append_transcript_event(
            &session.session_id,
            TranscriptEvent::ToolApprovalRequested {
                pending: pending.clone(),
            },
        )
        .await
        .unwrap();

    let snapshot = engine
        .resolve_tool_approval(
            &session.session_id,
            &pending.approval_id,
            PermissionDecision::Deny,
            PermissionRuleScope::Once,
            claude_code_rs::config::Settings::default(),
        )
        .await
        .unwrap();

    assert!(snapshot.pending_approvals.is_empty());
    assert!(snapshot
        .messages
        .last()
        .unwrap()
        .content
        .as_deref()
        .unwrap()
        .contains("permission_denied"));
}
