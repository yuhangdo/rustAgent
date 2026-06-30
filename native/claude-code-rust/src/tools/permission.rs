use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{ToolAccess, ToolSource};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    Allow,
    Ask,
    Deny,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionRuleScope {
    Once,
    Session,
    Persisted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolPermissionRequest {
    pub request_id: String,
    pub tool_name: String,
    pub source: ToolSource,
    pub access: ToolAccess,
    pub paths: Vec<String>,
    pub command: Option<String>,
    pub destination: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PermissionRule {
    pub tool_pattern: Option<String>,
    pub source: Option<ToolSource>,
    pub access: Option<ToolAccess>,
    pub path_prefix: Option<String>,
    pub command_prefix: Option<String>,
    pub destination: Option<String>,
    pub decision: PermissionDecision,
    pub scope: PermissionRuleScope,
}

impl PermissionRule {
    pub fn for_tool(
        tool_pattern: impl Into<String>,
        decision: PermissionDecision,
        scope: PermissionRuleScope,
    ) -> Self {
        Self {
            tool_pattern: Some(tool_pattern.into()),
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
            decision: PermissionDecision::Deny,
            scope: PermissionRuleScope::Persisted,
        }
    }

    pub fn matches(&self, request: &ToolPermissionRequest) -> bool {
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

fn wildcard_matches(pattern: &str, value: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => value.starts_with(prefix),
        None => pattern == value,
    }
}

fn path_prefix_matches(prefix: &str, path: &str) -> bool {
    if prefix == path {
        return true;
    }
    path.strip_prefix(prefix)
        .is_some_and(|tail| tail.starts_with('/') || tail.starts_with('\\'))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionPolicy {
    hard_denies: Vec<PermissionRule>,
    persisted_rules: Vec<PermissionRule>,
    session_rules: Vec<PermissionRule>,
    one_time: HashMap<String, PermissionDecision>,
    plan_mode: bool,
    auto_decisions: HashMap<ToolAccess, PermissionDecision>,
}

impl Default for PermissionPolicy {
    fn default() -> Self {
        Self {
            hard_denies: Vec::new(),
            persisted_rules: Vec::new(),
            session_rules: Vec::new(),
            one_time: HashMap::new(),
            plan_mode: false,
            auto_decisions: HashMap::new(),
        }
    }
}

impl PermissionPolicy {
    pub fn add_hard_deny(&mut self, mut rule: PermissionRule) {
        rule.decision = PermissionDecision::Deny;
        self.hard_denies.push(rule);
    }

    pub fn add_rule(&mut self, rule: PermissionRule) {
        match rule.scope {
            PermissionRuleScope::Persisted => self.persisted_rules.push(rule),
            PermissionRuleScope::Session => self.session_rules.push(rule),
            PermissionRuleScope::Once => {}
        }
    }

    pub fn record_once(&mut self, request_id: impl Into<String>, decision: PermissionDecision) {
        self.one_time.insert(request_id.into(), decision);
    }

    pub fn consume_once(&mut self, request_id: &str) -> Option<PermissionDecision> {
        self.one_time.remove(request_id)
    }

    pub fn set_plan_mode(&mut self, enabled: bool) {
        self.plan_mode = enabled;
    }

    pub fn set_auto_decision(&mut self, access: ToolAccess, decision: PermissionDecision) {
        self.auto_decisions.insert(access, decision);
    }

    pub fn evaluate(&self, request: &ToolPermissionRequest) -> PermissionDecision {
        if matching_decision(&self.hard_denies, request, PermissionDecision::Deny).is_some() {
            return PermissionDecision::Deny;
        }

        if self.plan_mode && !matches!(request.access, ToolAccess::ReadOnly | ToolAccess::Internal)
        {
            return PermissionDecision::Deny;
        }

        if matching_decision(&self.persisted_rules, request, PermissionDecision::Deny).is_some() {
            return PermissionDecision::Deny;
        }
        if matching_decision(&self.session_rules, request, PermissionDecision::Deny).is_some() {
            return PermissionDecision::Deny;
        }
        if let Some(decision) = self.one_time.get(&request.request_id) {
            return *decision;
        }
        if matching_decision(&self.persisted_rules, request, PermissionDecision::Allow).is_some() {
            return PermissionDecision::Allow;
        }
        if matching_decision(&self.session_rules, request, PermissionDecision::Allow).is_some() {
            return PermissionDecision::Allow;
        }
        if let Some(decision) = self.auto_decisions.get(&request.access) {
            return *decision;
        }
        if matches!(request.access, ToolAccess::ReadOnly | ToolAccess::Internal) {
            return PermissionDecision::Allow;
        }
        PermissionDecision::Ask
    }
}

fn matching_decision<'a>(
    rules: &'a [PermissionRule],
    request: &ToolPermissionRequest,
    decision: PermissionDecision,
) -> Option<&'a PermissionRule> {
    rules
        .iter()
        .rev()
        .find(|rule| rule.decision == decision && rule.matches(request))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PendingToolApproval {
    pub approval_id: String,
    pub run_id: String,
    pub tool_call_id: String,
    pub request: ToolPermissionRequest,
    pub input: Value,
    pub decision: Option<PermissionDecision>,
}

impl PendingToolApproval {
    pub fn new(
        run_id: impl Into<String>,
        tool_call_id: impl Into<String>,
        request: ToolPermissionRequest,
        input: Value,
    ) -> Self {
        Self {
            approval_id: Uuid::new_v4().to_string(),
            run_id: run_id.into(),
            tool_call_id: tool_call_id.into(),
            request,
            input,
            decision: None,
        }
    }
}
