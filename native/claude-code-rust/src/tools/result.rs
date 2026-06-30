use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolResultStatus {
    Success,
    Error,
    Denied,
    Cancelled,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ToolContentBlock {
    Text(String),
    Json(Value),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArtifactRef {
    pub artifact_id: String,
    pub relative_path: String,
    pub byte_size: u64,
    pub sha256: String,
    pub media_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolResult {
    pub tool_call_id: String,
    pub tool_name: String,
    pub status: ToolResultStatus,
    pub content: Vec<ToolContentBlock>,
    pub model_text: String,
    pub data: Option<Value>,
    pub error_code: Option<String>,
    pub metadata: HashMap<String, Value>,
    pub artifacts: Vec<ArtifactRef>,
}

impl ToolResult {
    pub fn error(
        tool_call_id: impl Into<String>,
        tool_name: impl Into<String>,
        status: ToolResultStatus,
        error_code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        let message = message.into();
        Self {
            tool_call_id: tool_call_id.into(),
            tool_name: tool_name.into(),
            status,
            content: vec![ToolContentBlock::Text(message.clone())],
            model_text: message,
            data: None,
            error_code: Some(error_code.into()),
            metadata: HashMap::new(),
            artifacts: Vec::new(),
        }
    }
}
