use agent_policy::{
    ExecutionMode, PermissionPolicy, PermissionRule, PermissionRuleScope, Route, RoutingInput,
    RuntimePolicy,
};
use agent_tool_kernel::{
    AuthorizationInput, PolicyDecision, ToolAccess, ToolAuthorizer, ToolSource,
};

fn request(access: ToolAccess) -> AuthorizationInput {
    AuthorizationInput {
        request_id: "request".into(),
        tool_name: "write_file".into(),
        source: ToolSource::Builtin,
        access,
        paths: vec!["/workspace/file".into()],
        command: None,
        destination: None,
    }
}

#[test]
fn hard_deny_beats_explicit_allow() {
    let mut policy = PermissionPolicy::default();
    policy.add_rule(PermissionRule::for_tool(
        "write_file",
        PolicyDecision::Allow,
        PermissionRuleScope::Session,
    ));
    policy.add_hard_deny(PermissionRule::for_access(ToolAccess::Write));

    assert_eq!(
        policy.evaluate(&request(ToolAccess::Write)),
        PolicyDecision::Deny
    );
}

#[test]
fn plan_mode_allows_reads_and_denies_mutations() {
    let policy = PermissionPolicy::default().with_mode(ExecutionMode::Plan);

    assert_eq!(
        policy.evaluate(&request(ToolAccess::ReadOnly)),
        PolicyDecision::Allow
    );
    assert_eq!(
        policy.evaluate(&request(ToolAccess::Write)),
        PolicyDecision::Deny
    );
}

#[test]
fn default_mutations_ask_and_read_only_is_allowed() {
    let policy = PermissionPolicy::default();

    assert_eq!(
        policy.evaluate(&request(ToolAccess::ReadOnly)),
        PolicyDecision::Allow
    );
    assert_eq!(
        policy.evaluate(&request(ToolAccess::Write)),
        PolicyDecision::Ask
    );
}

#[test]
fn routing_is_a_decision_not_execution() {
    let policy = RuntimePolicy::default();

    assert_eq!(
        policy.route(&RoutingInput::new("what is 2+2?", false)),
        Route::Quick
    );
    assert_eq!(
        policy.route(&RoutingInput::new("edit the project and run tests", true)),
        Route::AgentLoop
    );
}
