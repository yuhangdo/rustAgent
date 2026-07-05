use agent_protocol::ToolError;
use async_trait::async_trait;
use serde_json::{json, Value};

#[async_trait]
pub trait McpServerBackend: Send + Sync {
    async fn list_tools(&self) -> Result<Value, ToolError>;
    async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, ToolError>;
}

pub struct McpServer<B> {
    backend: B,
}

impl<B: McpServerBackend> McpServer<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    pub async fn handle(&self, request: Value) -> Value {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
        let result = match method {
            "initialize" => Ok(
                json!({"protocolVersion": crate::MCP_PROTOCOL_VERSION, "capabilities": {"tools": {}}, "serverInfo": {"name": "agent-mcp", "version": env!("CARGO_PKG_VERSION")}}),
            ),
            "tools/list" => self.backend.list_tools().await,
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                self.backend.call_tool(name, arguments).await
            }
            _ => Err(ToolError::new("method_not_found", method)),
        };
        match result {
            Ok(value) => json!({"jsonrpc": "2.0", "id": id, "result": value}),
            Err(error) => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": error.message, "data": {"code": error.code}}})
            }
        }
    }
}
