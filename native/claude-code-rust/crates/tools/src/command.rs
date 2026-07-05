use agent_protocol::ToolError;
use agent_tool_kernel::{
    Tool, ToolAccess, ToolConcurrency, ToolExecutionContext, ToolOutput, ToolSpec,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::process::Command;

pub struct ExecuteCommandTool;

#[async_trait]
impl Tool for ExecuteCommandTool {
    fn spec(&self) -> ToolSpec {
        let mut spec = ToolSpec::read_only("execute_command", "Run a shell command inside the workspace", json!({
            "type": "object", "required": ["command"], "properties": {"command": {"type": "string"}}
        })).with_access(ToolAccess::Destructive);
        spec.concurrency = ToolConcurrency::Serial;
        spec
    }

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        let command = input
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::new("invalid_tool_input", "command must be a string"))?;
        #[cfg(windows)]
        let mut child = {
            let mut value = Command::new("powershell");
            value.args(["-NoProfile", "-NonInteractive", "-Command", command]);
            value
        };
        #[cfg(not(windows))]
        let mut child = {
            let mut value = Command::new("sh");
            value.args(["-c", command]);
            value
        };
        let output = child
            .current_dir(context.workspace.root())
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|error| ToolError::new("command_spawn", error.to_string()))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::text(format!(
            "exit_code: {}\nstdout:\n{}\nstderr:\n{}",
            output.status.code().unwrap_or(-1),
            stdout,
            stderr
        )))
    }
}
