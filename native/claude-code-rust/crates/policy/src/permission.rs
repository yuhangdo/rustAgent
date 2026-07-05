use std::collections::HashMap;

use agent_tool_kernel::{
    AuthorizationInput, PolicyDecision, ToolAccess, ToolAuthorizer, ToolSource,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    #[default]
    Standard,
    Plan,
    Auto,
    Coordinator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionRuleScope {
    Once,
    Session,
    Persisted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRule {
    pub tool_pattern: Option<String>,
    pub source: Option<ToolSource>,
    pub access: Option<ToolAccess>,
    pub path_prefix: Option<String>,
    pub command_prefix: Option<String>,
    pub destination: Option<String>,
    pub decision: PolicyDecision,
    pub scope: PermissionRuleScope,
}

impl PermissionRule {
    pub fn for_tool(
        pattern: impl Into<String>,
        decision: PolicyDecision,
        scope: PermissionRuleScope,
    ) -> Self {
        Self {
            tool_pattern: Some(pattern.into()),
            source: None,
            access: None,
            path_prefix: None,
            command_prefix: None,
            destination: None,
            decision,
            scope,
        }
    }

    pub fn for_access(access: ToolAccess) -> Self {
        Self {
            tool_pattern: None,
            source: None,
            access: Some(access),
            path_prefix: None,
            command_prefix: None,
            destination: None,
            decision: PolicyDecision::Deny,
            scope: PermissionRuleScope::Persisted,
        }
    }

    pub fn matches(&self, request: &AuthorizationInput) -> bool {
        self.tool_pattern
            .as_deref()
            .is_none_or(|pattern| wildcard_matches(pattern, &request.tool_name))
            && self.source.is_none_or(|source| source == request.source)
            && self.access.is_none_or(|access| access == request.access)
            && self.path_prefix.as_deref().is_none_or(|prefix| {
                request
                    .paths
                    .iter()
                    .any(|path| path_prefix_matches(prefix, path))
            })
            && self.command_prefix.as_deref().is_none_or(|prefix| {
                request
                    .command
                    .as_deref()
                    .is_some_and(|command| command.starts_with(prefix))
            })
            && self
                .destination
                .as_deref()
                .is_none_or(|destination| request.destination.as_deref() == Some(destination))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionPolicy {
    mode: ExecutionMode,
    hard_denies: Vec<PermissionRule>,
    persisted_rules: Vec<PermissionRule>,
    session_rules: Vec<PermissionRule>,
    one_time: HashMap<String, PolicyDecision>,
    auto_decisions: HashMap<ToolAccess, PolicyDecision>,
}

impl Default for PermissionPolicy {
    fn default() -> Self {
        Self {
            mode: ExecutionMode::Standard,
            hard_denies: Vec::new(),
            persisted_rules: Vec::new(),
            session_rules: Vec::new(),
            one_time: HashMap::new(),
            auto_decisions: HashMap::new(),
        }
    }
}

impl PermissionPolicy {
    pub fn with_mode(mut self, mode: ExecutionMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn add_hard_deny(&mut self, mut rule: PermissionRule) {
        rule.decision = PolicyDecision::Deny;
        self.hard_denies.push(rule);
    }

    pub fn add_rule(&mut self, rule: PermissionRule) {
        match rule.scope {
            PermissionRuleScope::Persisted => self.persisted_rules.push(rule),
            PermissionRuleScope::Session => self.session_rules.push(rule),
            PermissionRuleScope::Once => {}
        }
    }

    pub fn record_once(&mut self, request_id: impl Into<String>, decision: PolicyDecision) {
        self.one_time.insert(request_id.into(), decision);
    }

    pub fn set_auto_decision(&mut self, access: ToolAccess, decision: PolicyDecision) {
        self.auto_decisions.insert(access, decision);
    }

    fn decide(&self, request: &AuthorizationInput) -> PolicyDecision {
        if matching(&self.hard_denies, request, PolicyDecision::Deny) {
            return PolicyDecision::Deny;
        }
        if self.mode == ExecutionMode::Plan
            && !matches!(request.access, ToolAccess::ReadOnly | ToolAccess::Internal)
        {
            return PolicyDecision::Deny;
        }
        if matching(&self.persisted_rules, request, PolicyDecision::Deny)
            || matching(&self.session_rules, request, PolicyDecision::Deny)
        {
            return PolicyDecision::Deny;
        }
        if let Some(decision) = self.one_time.get(&request.request_id) {
            return *decision;
        }
        if matching(&self.persisted_rules, request, PolicyDecision::Allow)
            || matching(&self.session_rules, request, PolicyDecision::Allow)
        {
            return PolicyDecision::Allow;
        }
        if let Some(decision) = self.auto_decisions.get(&request.access) {
            return *decision;
        }
        if matches!(request.access, ToolAccess::ReadOnly | ToolAccess::Internal) {
            PolicyDecision::Allow
        } else {
            PolicyDecision::Ask
        }
    }
}

impl ToolAuthorizer for PermissionPolicy {
    fn evaluate(&self, input: &AuthorizationInput) -> PolicyDecision {
        self.decide(input)
    }
}

fn matching(
    rules: &[PermissionRule],
    request: &AuthorizationInput,
    decision: PolicyDecision,
) -> bool {
    rules
        .iter()
        .rev()
        .any(|rule| rule.decision == decision && rule.matches(request))
}

fn wildcard_matches(pattern: &str, value: &str) -> bool {
    pattern
        .strip_suffix('*')
        .map_or(pattern == value, |prefix| value.starts_with(prefix))
}

fn path_prefix_matches(prefix: &str, path: &str) -> bool {
    prefix == path
        || path
            .strip_prefix(prefix)
            .is_some_and(|tail| tail.starts_with('/') || tail.starts_with('\\'))
}
