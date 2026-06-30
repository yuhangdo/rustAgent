use async_trait::async_trait;
use claude_code_rs::mcp::client::{
    normalized_mcp_tool_name, McpClient, McpRpcTransport, RemoteMcpTool,
};
use claude_code_rs::tools::{Tool, ToolAccess, ToolSource};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

struct FakeTransport {
    methods: Mutex<Vec<String>>,
}

#[async_trait]
impl McpRpcTransport for FakeTransport {
    async fn request(&self, method: &str, _params: Value) -> anyhow::Result<Value> {
        self.methods.lock().unwrap().push(method.to_string());
        match method {
            "initialize" => Ok(json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {"tools": {}}
            })),
            "tools/list" => Ok(json!({
                "tools": [{
                    "name": "lookup item",
                    "description": "Lookup a remote item",
                    "inputSchema": {
                        "type": "object",
                        "required": ["id"],
                        "properties": {"id": {"type": "string"}}
                    },
                    "annotations": {"readOnlyHint": true}
                }]
            })),
            "tools/call" => Ok(json!({
                "content": [{"type": "text", "text": "remote result"}],
                "isError": false
            })),
            _ => panic!("unexpected request: {method}"),
        }
    }

    async fn notify(&self, method: &str, _params: Value) -> anyhow::Result<()> {
        self.methods.lock().unwrap().push(method.to_string());
        Ok(())
    }
}

#[tokio::test]
async fn client_initializes_discovers_and_calls_remote_tools() {
    let transport = Arc::new(FakeTransport {
        methods: Mutex::new(Vec::new()),
    });
    let client = Arc::new(McpClient::new("inventory", transport.clone()));
    client.initialize().await.unwrap();
    let descriptors = client.list_tools().await.unwrap();
    assert_eq!(descriptors.len(), 1);

    let tool = RemoteMcpTool::new(client, descriptors[0].clone());
    assert_eq!(tool.name(), "mcp__inventory__lookup_item");
    assert_eq!(tool.spec().source, ToolSource::Mcp);
    // Remote read-only claims are advisory; the local network boundary still asks.
    assert_eq!(tool.access(), ToolAccess::Network);
    let output = tool.execute(json!({"id": "42"})).await.unwrap();
    assert_eq!(output.content, "remote result");

    assert_eq!(
        transport.methods.lock().unwrap().as_slice(),
        [
            "initialize",
            "notifications/initialized",
            "tools/list",
            "tools/call"
        ]
    );
}

#[test]
fn mcp_names_are_stable_and_registry_safe() {
    assert_eq!(
        normalized_mcp_tool_name("My Server", "Find/File"),
        "mcp__my_server__find_file"
    );
}
