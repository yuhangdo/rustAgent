use agent_protocol::ToolError;
use agent_tool_kernel::{
    Tool, ToolAccess, ToolConcurrency, ToolExecutionContext, ToolOutput, ToolSpec,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::process::Command;

pub struct GitTool;

#[async_trait]
impl Tool for GitTool {
    fn spec(&self) -> ToolSpec {
        let mut spec = ToolSpec::read_only(
            "git",
            "Run an allowlisted git operation",
            json!({
                "type": "object", "required": ["operation"],
                "properties": {"operation": {"type": "string", "enum": ["status", "diff", "log", "add", "commit"]}, "args": {"type": "array", "items": {"type": "string"}}}
            }),
        );
        spec.concurrency = ToolConcurrency::Serial;
        spec
    }

    fn access_for_input(&self, input: &Value) -> ToolAccess {
        match input.get("operation").and_then(Value::as_str) {
            Some("status" | "diff" | "log") => ToolAccess::ReadOnly,
            _ => ToolAccess::Write,
        }
    }

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let operation = input
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::new("invalid_tool_input", "operation must be a string"))?;
        if !["status", "diff", "log", "add", "commit"].contains(&operation) {
            return Err(ToolError::new("unsupported_git_operation", operation));
        }
        let args = input
            .get("args")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| ToolError::new("invalid_tool_input", "git args must be strings"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let output = Command::new("git")
            .arg(operation)
            .args(args)
            .current_dir(context.workspace.root())
            .output()
            .await
            .map_err(|error| ToolError::new("git_spawn", error.to_string()))?;
        Ok(ToolOutput::text(format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )))
    }
}
