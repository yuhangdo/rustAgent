//! Optional skills, plugins, and hook contracts without runtime ownership.

use std::collections::BTreeMap;
use std::sync::Arc;

use agent_protocol::AgentError;
use agent_tool_kernel::Tool;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDefinition {
    pub name: String,
    pub description: String,
    pub instructions: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub skills: Vec<SkillDefinition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookPhase {
    BeforeQuery,
    BeforeModel,
    BeforeTool,
    AfterTool,
    AfterQuery,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookInput {
    pub phase: HookPhase,
    pub payload: Value,
}

#[async_trait]
pub trait Hook: Send + Sync {
    fn name(&self) -> &str;
    fn phase(&self) -> HookPhase;
    fn priority(&self) -> i32 {
        0
    }
    async fn invoke(&self, input: HookInput) -> Result<HookInput, AgentError>;
}

#[derive(Default)]
pub struct ExtensionRegistry {
    plugins: BTreeMap<String, PluginManifest>,
    hooks: Vec<Arc<dyn Hook>>,
    tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl ExtensionRegistry {
    pub fn register_plugin(&mut self, plugin: PluginManifest) -> Result<(), ExtensionError> {
        if self.plugins.contains_key(&plugin.name) {
            return Err(ExtensionError::DuplicatePlugin(plugin.name));
        }
        self.plugins.insert(plugin.name.clone(), plugin);
        Ok(())
    }

    pub fn register_hook(&mut self, hook: Arc<dyn Hook>) {
        self.hooks.push(hook);
        self.hooks
            .sort_by_key(|hook| (hook.phase(), -hook.priority(), hook.name().to_string()));
    }

    pub fn register_tool(&mut self, tool: Arc<dyn Tool>) -> Result<(), ExtensionError> {
        let name = tool.spec().name;
        if self.tools.insert(name.clone(), tool).is_some() {
            return Err(ExtensionError::DuplicateTool(name));
        }
        Ok(())
    }

    pub fn skills(&self) -> Vec<&SkillDefinition> {
        self.plugins
            .values()
            .flat_map(|plugin| &plugin.skills)
            .collect()
    }

    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.tools.values().cloned().collect()
    }

    pub async fn run_hooks(&self, mut input: HookInput) -> Result<HookInput, AgentError> {
        let phase = input.phase;
        for hook in self.hooks.iter().filter(|hook| hook.phase() == phase) {
            input = hook.invoke(input).await?;
        }
        Ok(input)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionError {
    DuplicatePlugin(String),
    DuplicateTool(String),
}

impl std::fmt::Display for ExtensionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicatePlugin(name) => write!(formatter, "duplicate plugin: {name}"),
            Self::DuplicateTool(name) => write!(formatter, "duplicate extension tool: {name}"),
        }
    }
}

impl std::error::Error for ExtensionError {}
