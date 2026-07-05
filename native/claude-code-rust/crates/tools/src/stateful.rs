use agent_protocol::ToolError;
use agent_tool_kernel::{
    Tool, ToolAccess, ToolConcurrency, ToolExecutionContext, ToolOutput, ToolSpec,
};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct TaskTool;
pub struct NoteTool;
pub struct PlanTool;

#[async_trait]
impl Tool for TaskTool {
    fn spec(&self) -> ToolSpec {
        stateful_spec(
            "task",
            "Read or replace the session task list",
            json!({
                "type": "object", "required": ["action"],
                "properties": {"action": {"type": "string", "enum": ["get", "set"]}, "tasks": {"type": "array"}}
            }),
        )
    }
    fn access_for_input(&self, input: &Value) -> ToolAccess {
        action_access(input)
    }
    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        state_file(input, context, "tasks.json", Value::Array(Vec::new())).await
    }
}

#[async_trait]
impl Tool for NoteTool {
    fn spec(&self) -> ToolSpec {
        stateful_spec(
            "note",
            "Read or replace workspace notes",
            text_state_schema(),
        )
    }
    fn access_for_input(&self, input: &Value) -> ToolAccess {
        action_access(input)
    }
    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        state_file(input, context, "notes.json", Value::String(String::new())).await
    }
}

#[async_trait]
impl Tool for PlanTool {
    fn spec(&self) -> ToolSpec {
        stateful_spec(
            "plan",
            "Read or replace the current implementation plan",
            text_state_schema(),
        )
    }
    fn access_for_input(&self, input: &Value) -> ToolAccess {
        action_access(input)
    }
    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        state_file(input, context, "plan.json", Value::String(String::new())).await
    }
}

fn stateful_spec(name: &str, description: &str, schema: Value) -> ToolSpec {
    let mut spec = ToolSpec::read_only(name, description, schema);
    spec.concurrency = ToolConcurrency::Serial;
    spec
}

fn text_state_schema() -> Value {
    json!({"type": "object", "required": ["action"], "properties": {"action": {"type": "string", "enum": ["get", "set"]}, "content": {"type": "string"}}})
}

fn action_access(input: &Value) -> ToolAccess {
    if input.get("action").and_then(Value::as_str) == Some("get") {
        ToolAccess::ReadOnly
    } else {
        ToolAccess::Write
    }
}

async fn state_file(
    input: Value,
    context: &ToolExecutionContext,
    name: &str,
    default: Value,
) -> Result<ToolOutput, ToolError> {
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::new("invalid_tool_input", "action must be a string"))?;
    let directory = context.workspace.resolve_write(".agent")?;
    let path = context.workspace.resolve_write(format!(".agent/{name}"))?;
    match action {
        "get" => {
            let value = match tokio::fs::read_to_string(path).await {
                Ok(content) => serde_json::from_str(&content).map_err(json_error)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => default,
                Err(error) => return Err(io_error(error)),
            };
            Ok(ToolOutput::json(value))
        }
        "set" => {
            let value = input
                .get("tasks")
                .or_else(|| input.get("content"))
                .cloned()
                .ok_or_else(|| {
                    ToolError::new("invalid_tool_input", "set requires tasks or content")
                })?;
            tokio::fs::create_dir_all(directory)
                .await
                .map_err(io_error)?;
            tokio::fs::write(path, serde_json::to_vec_pretty(&value).map_err(json_error)?)
                .await
                .map_err(io_error)?;
            Ok(ToolOutput::json(value))
        }
        _ => Err(ToolError::new(
            "invalid_tool_input",
            "action must be get or set",
        )),
    }
}

fn io_error(error: std::io::Error) -> ToolError {
    ToolError::new("tool_io", error.to_string())
}
fn json_error(error: serde_json::Error) -> ToolError {
    ToolError::new("tool_json", error.to_string())
}
