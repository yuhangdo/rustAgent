//! File Write Tool

use super::{Tool, ToolError, ToolOutput};
use async_trait::async_trait;
use serde_json;
use std::path::Path;

pub struct FileWriteTool;

impl Default for FileWriteTool {
    fn default() -> Self {
        Self::new()
    }
}

impl FileWriteTool {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Tool for FileWriteTool {
    fn access(&self) -> super::ToolAccess {
        super::ToolAccess::Write
    }

    fn name(&self) -> &str {
        "file_write"
    }

    fn description(&self) -> &str {
        "Write content to a new file or overwrite an existing file"
    }

    fn input_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "file_path": {
                    "type": "string",
                    "description": "Path to the file to write"
                },
                "content": {
                    "type": "string",
                    "description": "Content to write to the file"
                }
            },
            "required": ["file_path", "content"]
        })
    }

    fn spec(&self) -> super::ToolSpec {
        super::ToolSpec::builtin(
            self.name(),
            self.description(),
            "Writing file",
            self.input_schema(),
            super::ToolAccess::Write,
            super::ToolConcurrency::SerialPerPath,
            super::ToolRenderKind::File,
            vec![super::ToolPathField {
                field: "file_path".into(),
                access: super::ToolPathAccess::Write,
            }],
            12_000,
        )
    }

    async fn execute(&self, input: serde_json::Value) -> Result<ToolOutput, ToolError> {
        let file_path = input["file_path"].as_str().ok_or_else(|| ToolError {
            message: "file_path is required".to_string(),
            code: Some("missing_parameter".to_string()),
        })?;

        let content = input["content"].as_str().ok_or_else(|| ToolError {
            message: "content is required".to_string(),
            code: Some("missing_parameter".to_string()),
        })?;

        let path = Path::new(file_path);

        super::atomic_write::atomic_write(path, content.as_bytes()).map_err(|e| ToolError {
            message: format!("Failed to write file: {}", e),
            code: Some("write_error".to_string()),
        })?;

        Ok(ToolOutput {
            output_type: "text".to_string(),
            content: format!("Successfully wrote {}", file_path),
            metadata: std::collections::HashMap::new(),
        })
    }
}
