//! Tools Module - File operations, commands, search, etc.

pub mod artifact;
mod atomic_write;
pub mod contracts;
pub mod execute_command;
pub mod executor;
pub mod file_edit;
pub mod file_read;
pub mod file_write;
pub mod git_operations;
pub mod list_files;
pub mod note_edit;
pub mod permission;
pub mod result;
pub mod schema;
pub mod search;
pub mod task_management;
pub mod tool_search;
pub mod workspace;

pub use artifact::ArtifactStore;
pub use contracts::{
    InterruptBehavior, ToolConcurrency, ToolPathAccess, ToolPathField, ToolRenderKind, ToolSource,
    ToolSpec,
};

pub use execute_command::ExecuteCommandTool;
pub use executor::{
    NoopToolCancellation, NoopToolProgressSink, ToolCancellation, ToolExecutionContext,
    ToolExecutionOutcome, ToolExecutionRequest, ToolExecutor, ToolProgress, ToolProgressSink,
};
pub use file_edit::FileEditTool;
pub use file_read::FileReadTool;
pub use file_write::FileWriteTool;
pub use git_operations::GitOperationsTool;
pub use list_files::ListFilesTool;
pub use note_edit::NoteEditTool;
pub use permission::{
    PendingToolApproval, PermissionDecision, PermissionPolicy, PermissionRule, PermissionRuleScope,
    ToolPermissionRequest,
};
pub use result::{ArtifactRef, ToolContentBlock, ToolResult, ToolResultStatus};
pub use schema::{validate_json_input, ToolInputValidationError};
pub use search::SearchTool;
pub use task_management::TaskManagementTool;
pub use tool_search::{ToolSearchTool, TOOL_SEARCH_NAME};
pub use workspace::WorkspaceGrant;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ToolAccess {
    ReadOnly,
    Write,
    Destructive,
    Network,
    ExternalSideEffect,
    Internal,
}

/// Tool trait for all tools
#[async_trait]
pub trait Tool: Send + Sync {
    /// Tool name
    fn name(&self) -> &str;

    /// Tool description
    fn description(&self) -> &str;

    /// Tool input schema
    fn input_schema(&self) -> serde_json::Value;

    /// Execute the tool
    async fn execute(&self, input: serde_json::Value) -> Result<ToolOutput, ToolError>;

    /// Execute with provider-independent workspace, cancellation, progress, and artifact context.
    async fn execute_with_context(
        &self,
        input: serde_json::Value,
        _context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        self.execute(input).await
    }

    /// Tool access class used by safety policies such as Plan Mode.
    fn access(&self) -> ToolAccess {
        ToolAccess::Destructive
    }

    /// Refine access for multi-operation tools while keeping the descriptor conservative.
    fn access_for_input(&self, _input: &serde_json::Value) -> ToolAccess {
        self.access()
    }

    /// Stable descriptor used by discovery, validation, policy, and rendering.
    fn spec(&self) -> ToolSpec {
        let mut spec = ToolSpec::compat(self.name(), self.description(), self.input_schema());
        spec.access = self.access();
        spec
    }

    /// Convert to OpenAI-compatible function definition
    fn tool_definition(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "function",
            "function": {
                "name": self.name(),
                "description": self.description(),
                "parameters": self.input_schema()
            }
        })
    }
}

/// Tool output
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutput {
    /// Output type
    pub output_type: String,
    /// Output content
    pub content: String,
    /// Metadata
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Tool error
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolError {
    /// Error message
    pub message: String,
    /// Error code
    pub code: Option<String>,
}

/// Tool registry
pub struct ToolRegistry {
    /// Registered tools
    tools: HashMap<String, Box<dyn Tool>>,
    /// Alias to canonical-name index.
    aliases: HashMap<String, String>,
    /// Shared sub-agent task manager, if sub-agent tools are registered.
    sub_agent_manager: Option<crate::sub_agents::SubAgentManager>,
}

impl ToolRegistry {
    /// Create an empty tool registry for restricted agent modes.
    pub fn empty() -> Self {
        Self {
            tools: HashMap::new(),
            aliases: HashMap::new(),
            sub_agent_manager: None,
        }
    }

    /// Create a new tool registry
    pub fn new() -> Self {
        let mut registry = Self::empty();

        // Register built-in tools
        registry.register(Box::new(file_read::FileReadTool::new()));
        registry.register(Box::new(file_edit::FileEditTool::new()));
        registry.register(Box::new(file_write::FileWriteTool::new()));
        registry.register(Box::new(execute_command::ExecuteCommandTool::new()));
        registry.register(Box::new(search::SearchTool::new()));
        registry.register(Box::new(list_files::ListFilesTool::new()));
        registry.register(Box::new(git_operations::GitOperationsTool::new()));
        registry.register(Box::new(task_management::TaskManagementTool::new()));
        registry.register(Box::new(note_edit::NoteEditTool::new()));

        registry
    }

    /// Register a tool
    pub fn register(&mut self, tool: Box<dyn Tool>) {
        self.try_register(tool)
            .expect("built-in tool names and aliases must be unique");
    }

    /// Register the internal deferred-tool discovery tool from the current snapshot.
    pub fn register_tool_search(&mut self) {
        if self.get(TOOL_SEARCH_NAME).is_some() {
            return;
        }
        let candidates = self
            .tools
            .values()
            .map(|tool| tool.spec())
            .filter(|spec| spec.deferred)
            .collect();
        self.register(Box::new(ToolSearchTool::new(candidates)));
    }

    /// Register a tool while rejecting canonical-name and alias collisions.
    pub fn try_register(&mut self, tool: Box<dyn Tool>) -> Result<(), ToolRegistryError> {
        let spec = tool.spec();
        if spec.name != tool.name() {
            return Err(ToolRegistryError::invalid_descriptor(format!(
                "descriptor name '{}' does not match executor name '{}'",
                spec.name,
                tool.name()
            )));
        }

        let mut claimed = Vec::with_capacity(spec.aliases.len() + 1);
        claimed.push(spec.name.clone());
        claimed.extend(spec.aliases.iter().cloned());
        for name in &claimed {
            if name.is_empty()
                || self.tools.contains_key(name)
                || self.aliases.contains_key(name)
                || claimed
                    .iter()
                    .filter(|candidate| *candidate == name)
                    .count()
                    > 1
            {
                return Err(ToolRegistryError::collision(name));
            }
        }

        for alias in spec.aliases {
            self.aliases.insert(alias, spec.name.clone());
        }
        self.tools.insert(spec.name, tool);
        Ok(())
    }

    /// Register Plan Mode transition tools bound to a shared Plan Mode session.
    pub fn register_plan_mode_tools(&mut self, session: crate::plan_mode::PlanModeSession) {
        for tool in crate::plan_mode::plan_mode_tools(session) {
            self.register(tool);
        }
    }

    /// Register the general sub-agent tools bound to one shared manager.
    pub fn register_sub_agent_tools(&mut self, settings: crate::config::Settings) {
        if self.sub_agent_manager.is_some() {
            return;
        }
        match crate::sub_agents::sub_agent_tools(settings) {
            Ok((manager, tools)) => {
                for tool in tools {
                    self.register(tool);
                }
                self.sub_agent_manager = Some(manager);
            }
            Err(error) => {
                tracing::warn!("failed to register sub-agent tools: {}", error);
            }
        }
    }

    /// Register sub-agent tools with an externally-owned manager.
    pub fn register_sub_agent_tools_with_manager(
        &mut self,
        manager: crate::sub_agents::SubAgentManager,
    ) {
        if self.sub_agent_manager.is_some() {
            return;
        }
        for tool in crate::sub_agents::sub_agent_tools_with_manager(manager.clone()) {
            self.register(tool);
        }
        self.sub_agent_manager = Some(manager);
    }

    /// Drain background sub-agent notifications for the next model turn.
    pub async fn drain_sub_agent_notifications(
        &self,
    ) -> Vec<crate::sub_agents::SubAgentNotification> {
        match &self.sub_agent_manager {
            Some(manager) => manager.drain_notifications().await,
            None => Vec::new(),
        }
    }

    /// Get a tool by name
    pub fn get(&self, name: &str) -> Option<&dyn Tool> {
        let canonical = self.canonical_name(name)?;
        self.tools.get(canonical).map(|b| b.as_ref())
    }

    /// Resolve a canonical name or alias to the registered canonical name.
    pub fn canonical_name<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        if self.tools.contains_key(name) {
            Some(name)
        } else {
            self.aliases.get(name).map(String::as_str)
        }
    }

    /// List all tools
    pub fn list(&self) -> Vec<&dyn Tool> {
        self.tools.values().map(|b| b.as_ref()).collect()
    }

    /// Execute a tool
    pub async fn execute(
        &self,
        name: &str,
        input: serde_json::Value,
    ) -> Result<ToolOutput, ToolError> {
        match self.get(name) {
            Some(tool) => tool.execute(input).await,
            None => Err(ToolError {
                message: format!("Tool not found: {}", name),
                code: Some("tool_not_found".to_string()),
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolRegistryError {
    pub code: String,
    pub message: String,
}

impl ToolRegistryError {
    fn collision(name: &str) -> Self {
        Self {
            code: "tool_name_collision".into(),
            message: format!("Tool name or alias is already registered: {name}"),
        }
    }

    fn invalid_descriptor(message: String) -> Self {
        Self {
            code: "invalid_tool_descriptor".into(),
            message,
        }
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}
