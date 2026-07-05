use std::sync::Arc;

use agent_protocol::ToolError;
use agent_tool_kernel::{
    Tool, ToolAccess, ToolConcurrency, ToolExecutionContext, ToolOutput, ToolSource, ToolSpec,
};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::McpTransport;

pub struct McpClient {
    server_name: String,
    transport: Arc<dyn McpTransport>,
}

impl McpClient {
    pub fn new(server_name: impl Into<String>, transport: Arc<dyn McpTransport>) -> Self {
        Self {
            server_name: server_name.into(),
            transport,
        }
    }

    pub async fn initialize(&self) -> Result<(), ToolError> {
        self.transport.request("initialize", json!({
            "protocolVersion": crate::MCP_PROTOCOL_VERSION,
            "capabilities": {}, "clientInfo": {"name": "agent-mcp", "version": env!("CARGO_PKG_VERSION")}
        })).await?;
        self.transport
            .notify("notifications/initialized", json!({}))
            .await
    }

    pub async fn remote_tools(self: &Arc<Self>) -> Result<Vec<Arc<dyn Tool>>, ToolError> {
        let response = self.transport.request("tools/list", json!({})).await?;
        let list: McpToolList = serde_json::from_value(response)
            .map_err(|error| ToolError::new("mcp_tool_list", error.to_string()))?;
        Ok(list
            .tools
            .into_iter()
            .map(|tool| {
                Arc::new(RemoteMcpTool {
                    client: self.clone(),
                    remote_name: tool.name.clone(),
                    spec: remote_spec(&self.server_name, tool),
                }) as Arc<dyn Tool>
            })
            .collect())
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<ToolOutput, ToolError> {
        let response = self
            .transport
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await?;
        if response.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(ToolError::new("mcp_tool_error", render_content(&response)));
        }
        Ok(ToolOutput::text(render_content(&response)))
    }
}

pub struct RemoteMcpTool {
    client: Arc<McpClient>,
    remote_name: String,
    spec: ToolSpec,
}

#[async_trait]
impl Tool for RemoteMcpTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }
    async fn execute(
        &self,
        input: Value,
        _context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError> {
        self.client.call_tool(&self.remote_name, input).await
    }
}

#[derive(Deserialize)]
struct McpToolList {
    tools: Vec<McpToolDescription>,
}

#[derive(Deserialize)]
struct McpToolDescription {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(rename = "inputSchema", default = "object_schema")]
    input_schema: Value,
}

fn remote_spec(server: &str, remote: McpToolDescription) -> ToolSpec {
    let mut spec = ToolSpec::read_only(
        format!("mcp__{}__{}", sanitize(server), sanitize(&remote.name)),
        remote.description,
        remote.input_schema,
    )
    .with_access(ToolAccess::ExternalSideEffect);
    spec.source = ToolSource::Mcp;
    spec.concurrency = ToolConcurrency::Serial;
    spec
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn object_schema() -> Value {
    json!({"type": "object"})
}

fn render_content(response: &Value) -> String {
    response
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|block| match block.get("type").and_then(Value::as_str) {
            Some("text") => block.get("text").and_then(Value::as_str).map(str::to_owned),
            Some("resource") | Some("resource_link") => Some(block.to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
