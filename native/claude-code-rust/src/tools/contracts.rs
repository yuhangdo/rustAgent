use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ToolAccess;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    Builtin,
    Mcp,
    Plugin,
    Internal,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolConcurrency {
    Safe,
    Serial,
    SerialPerPath,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InterruptBehavior {
    Cancel,
    Block,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolRenderKind {
    Text,
    Json,
    Command,
    File,
    Diff,
    Search,
    Agent,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolPathAccess {
    Read,
    Write,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolPathField {
    pub field: String,
    pub access: ToolPathAccess,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub activity_description: String,
    pub input_schema: Value,
    pub output_schema: Option<Value>,
    pub source: ToolSource,
    pub access: ToolAccess,
    pub concurrency: ToolConcurrency,
    pub interrupt: InterruptBehavior,
    pub path_fields: Vec<ToolPathField>,
    pub max_result_chars: usize,
    pub render_kind: ToolRenderKind,
    pub deferred: bool,
    pub always_load: bool,
    pub available: bool,
}

impl ToolSpec {
    #[allow(clippy::too_many_arguments)]
    pub fn builtin(
        name: impl Into<String>,
        description: impl Into<String>,
        activity_description: impl Into<String>,
        input_schema: Value,
        access: ToolAccess,
        concurrency: ToolConcurrency,
        render_kind: ToolRenderKind,
        path_fields: Vec<ToolPathField>,
        max_result_chars: usize,
    ) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            description: description.into(),
            activity_description: activity_description.into(),
            input_schema,
            output_schema: None,
            source: ToolSource::Builtin,
            access,
            concurrency,
            interrupt: InterruptBehavior::Cancel,
            path_fields,
            max_result_chars,
            render_kind,
            deferred: false,
            always_load: true,
            available: true,
        }
    }

    pub fn compat(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            description: description.into(),
            activity_description: "Running tool".into(),
            input_schema,
            output_schema: None,
            source: ToolSource::Builtin,
            access: ToolAccess::Destructive,
            concurrency: ToolConcurrency::Serial,
            interrupt: InterruptBehavior::Cancel,
            path_fields: Vec::new(),
            max_result_chars: 12_000,
            render_kind: ToolRenderKind::Text,
            deferred: false,
            always_load: true,
            available: true,
        }
    }
}
