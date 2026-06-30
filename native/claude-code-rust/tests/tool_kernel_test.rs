use claude_code_rs::tools::{validate_json_input, ToolAccess, ToolSpec, WorkspaceGrant};
use serde_json::json;
use tempfile::tempdir;

#[test]
fn legacy_tool_descriptor_defaults_to_destructive_access() {
    let spec = ToolSpec::compat("legacy_tool", "Legacy tool", json!({"type": "object"}));

    assert_eq!(spec.access, ToolAccess::Destructive);
}

#[test]
fn json_schema_validation_rejects_missing_required_input() {
    let schema = json!({
        "type": "object",
        "properties": {
            "file_path": {"type": "string"}
        },
        "required": ["file_path"]
    });

    let error = validate_json_input(&schema, &json!({})).expect_err("missing input");

    assert_eq!(error.code, "missing_required_property");
    assert!(error.message.contains("file_path"));
}

#[test]
fn workspace_grant_rejects_escape_and_allows_nested_new_file() {
    let workspace = tempdir().expect("workspace");
    let grant = WorkspaceGrant::new(workspace.path()).expect("workspace grant");

    assert!(grant.resolve_write("../outside.txt").is_err());

    let nested = grant
        .resolve_write("src/generated/output.txt")
        .expect("nested workspace path");
    assert!(nested.starts_with(grant.root()));
}
