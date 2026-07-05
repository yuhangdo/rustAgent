use std::sync::Arc;

use agent_mcp::{McpClient, McpTransport};
use agent_protocol::{RunId, ToolCallId, ToolError};
use agent_tool_kernel::{ToolExecutionContext, WorkspaceGrant};
use async_trait::async_trait;
use serde_json::{json, Value};

struct FakeTransport;

#[async_trait]
impl McpTransport for FakeTransport {
    async fn request(&self, method: &str, _params: Value) -> Result<Value, ToolError> {
        match method {
            "tools/list" => Ok(json!({"tools": [{
                "name": "lookup", "description": "look something up",
                "inputSchema": {"type": "object"}
            }]})),
            "tools/call" => Ok(json!({"content": [{"type": "text", "text": "found"}]})),
            _ => Err(ToolError::new("unknown_method", method)),
        }
    }

    async fn notify(&self, _method: &str, _params: Value) -> Result<(), ToolError> {
        Ok(())
    }
}

struct Active;
impl agent_protocol::Cancellation for Active {
    fn is_cancelled(&self) -> bool {
        false
    }
}

#[tokio::test]
async fn remote_tools_are_namespaced_and_adapted_to_the_kernel() {
    let client = Arc::new(McpClient::new("docs", Arc::new(FakeTransport)));
    let tools = client.remote_tools().await.unwrap();
    assert_eq!(tools[0].spec().name, "mcp__docs__lookup");

    let root = tempfile::tempdir().unwrap();
    let context = ToolExecutionContext {
        run_id: RunId::new("run"),
        tool_call_id: ToolCallId::new("call"),
        workspace: WorkspaceGrant::new(root.path()).unwrap(),
        cancellation: Arc::new(Active),
    };
    let output = tools[0].execute(json!({}), &context).await.unwrap();
    assert_eq!(output.content, "found");
}
