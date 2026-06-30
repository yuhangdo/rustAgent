use async_trait::async_trait;
use claude_code_rs::tools::{
    PendingToolApproval, PermissionDecision, PermissionPolicy, PermissionRule, PermissionRuleScope,
    Tool, ToolAccess, ToolError, ToolOutput, ToolPermissionRequest, ToolRegistry, ToolSpec,
};
use serde_json::json;
use std::collections::HashMap;

struct AliasTool;

#[async_trait]
impl Tool for AliasTool {
    fn name(&self) -> &str {
        "canonical_read"
    }

    fn description(&self) -> &str {
        "Read through an alias"
    }

    fn input_schema(&self) -> serde_json::Value {
        json!({"type": "object"})
    }

    fn access(&self) -> ToolAccess {
        ToolAccess::ReadOnly
    }

    fn spec(&self) -> ToolSpec {
        let mut spec = ToolSpec::compat(self.name(), self.description(), self.input_schema());
        spec.aliases = vec!["read_alias".into()];
        spec.access = ToolAccess::ReadOnly;
        spec
    }

    async fn execute(&self, _input: serde_json::Value) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput {
            output_type: "text".into(),
            content: "ok".into(),
            metadata: HashMap::new(),
        })
    }
}

fn request(access: ToolAccess) -> ToolPermissionRequest {
    ToolPermissionRequest {
        request_id: "request-1".into(),
        tool_name: "file_write".into(),
        source: claude_code_rs::tools::ToolSource::Builtin,
        access,
        paths: vec!["C:/workspace/src/lib.rs".into()],
        command: None,
        destination: None,
    }
}

#[test]
fn registry_resolves_alias_and_rejects_alias_collisions() {
    let mut registry = ToolRegistry::empty();
    registry.try_register(Box::new(AliasTool)).unwrap();

    assert_eq!(
        registry.canonical_name("read_alias"),
        Some("canonical_read")
    );
    assert_eq!(registry.get("read_alias").unwrap().name(), "canonical_read");

    let error = registry.try_register(Box::new(AliasTool)).unwrap_err();
    assert_eq!(error.code, "tool_name_collision");
}

#[test]
fn default_policy_allows_reads_and_asks_for_mutations() {
    let policy = PermissionPolicy::default();
    assert_eq!(
        policy.evaluate(&request(ToolAccess::ReadOnly)),
        PermissionDecision::Allow
    );
    assert_eq!(
        policy.evaluate(&request(ToolAccess::Write)),
        PermissionDecision::Ask
    );
}

#[test]
fn deny_rules_take_precedence_over_allow_and_one_time_decisions() {
    let mut policy = PermissionPolicy::default();
    policy.add_rule(PermissionRule::for_tool(
        "file_write",
        PermissionDecision::Allow,
        PermissionRuleScope::Session,
    ));
    policy.add_rule(PermissionRule::for_tool(
        "file_write",
        PermissionDecision::Deny,
        PermissionRuleScope::Persisted,
    ));
    policy.record_once("request-1", PermissionDecision::Allow);

    assert_eq!(
        policy.evaluate(&request(ToolAccess::Write)),
        PermissionDecision::Deny
    );
}

#[test]
fn hard_denies_and_plan_mode_cannot_be_bypassed() {
    let mut policy = PermissionPolicy::default();
    policy.add_hard_deny(PermissionRule::for_access(ToolAccess::Destructive));
    policy.record_once("request-1", PermissionDecision::Allow);
    assert_eq!(
        policy.evaluate(&request(ToolAccess::Destructive)),
        PermissionDecision::Deny
    );

    let mut plan_policy = PermissionPolicy::default();
    plan_policy.set_plan_mode(true);
    plan_policy.record_once("request-1", PermissionDecision::Allow);
    assert_eq!(
        plan_policy.evaluate(&request(ToolAccess::Write)),
        PermissionDecision::Deny
    );
}

#[test]
fn pending_approval_round_trips_without_losing_the_tool_call() {
    let pending = PendingToolApproval::new(
        "run-1",
        "call-1",
        request(ToolAccess::Write),
        json!({"path": "src/lib.rs", "content": "changed"}),
    );
    let encoded = serde_json::to_string(&pending).unwrap();
    let decoded: PendingToolApproval = serde_json::from_str(&encoded).unwrap();

    assert_eq!(decoded.run_id, "run-1");
    assert_eq!(decoded.tool_call_id, "call-1");
    assert_eq!(decoded.input["path"], "src/lib.rs");
    assert!(decoded.decision.is_none());
}
