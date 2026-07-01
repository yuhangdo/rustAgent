use std::collections::HashMap;
#[cfg(not(target_os = "android"))]
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[cfg(not(target_os = "android"))]
use tokio::process::Command;
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{Mutex, RwLock};

use crate::config::{McpClientTransportKind, McpConfig};
use crate::tools::{
    InterruptBehavior, Tool, ToolAccess, ToolConcurrency, ToolError, ToolOutput, ToolRenderKind,
    ToolSource, ToolSpec,
};

const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

#[async_trait]
pub trait McpRpcTransport: Send + Sync {
    async fn request(&self, method: &str, params: Value) -> Result<Value>;
    async fn notify(&self, method: &str, params: Value) -> Result<()>;
}

pub struct StreamableHttpTransport {
    client: reqwest::Client,
    url: String,
    headers: HashMap<String, String>,
    session_id: RwLock<Option<String>>,
    next_id: AtomicI64,
}

impl StreamableHttpTransport {
    pub fn new(url: impl Into<String>, headers: HashMap<String, String>) -> Result<Self> {
        let url = url.into();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(anyhow!("MCP Streamable HTTP URL must use http or https"));
        }
        Ok(Self {
            client: reqwest::Client::new(),
            url,
            headers,
            session_id: RwLock::new(None),
            next_id: AtomicI64::new(1),
        })
    }

    async fn send(&self, payload: Value) -> Result<Option<Value>> {
        let mut request = self
            .client
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header("MCP-Protocol-Version", MCP_PROTOCOL_VERSION)
            .json(&payload);
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        if let Some(session_id) = self.session_id.read().await.as_deref() {
            request = request.header("Mcp-Session-Id", session_id);
        }
        let response = request.send().await?.error_for_status()?;
        if let Some(session_id) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
        {
            *self.session_id.write().await = Some(session_id.to_string());
        }
        if response.status() == reqwest::StatusCode::ACCEPTED {
            return Ok(None);
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let body = response.text().await?;
        if content_type.contains("text/event-stream") {
            return parse_sse_response(&body).map(Some);
        }
        Ok(Some(serde_json::from_str(&body)?))
    }
}

#[async_trait]
impl McpRpcTransport for StreamableHttpTransport {
    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let response = self
            .send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?
            .ok_or_else(|| anyhow!("MCP server accepted request without a response"))?;
        extract_jsonrpc_result(response, id)
    }

    async fn notify(&self, method: &str, params: Value) -> Result<()> {
        let _ = self
            .send(json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .await?;
        Ok(())
    }
}

fn parse_sse_response(body: &str) -> Result<Value> {
    let mut first = None;
    for line in body.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.trim();
            if !data.is_empty() {
                let value: Value = serde_json::from_str(data)?;
                if value.get("id").is_some() {
                    return Ok(value);
                }
                first.get_or_insert(value);
            }
        }
    }
    first.ok_or_else(|| anyhow!("MCP SSE response contained no data event"))
}

struct StdioState {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

pub struct StdioClientTransport {
    state: Mutex<StdioState>,
    next_id: AtomicI64,
}

impl StdioClientTransport {
    #[cfg(not(target_os = "android"))]
    pub fn spawn(config: &McpConfig) -> Result<Self> {
        if config.command.trim().is_empty() {
            return Err(anyhow!("MCP stdio configuration requires a command"));
        }
        let mut command = Command::new(&config.command);
        command
            .args(&config.args)
            .envs(&config.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(cwd) = &config.cwd {
            command.current_dir(cwd);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("Failed to start MCP server {}", config.name))?;
        let stdin = child.stdin.take().context("MCP process has no stdin")?;
        let stdout = child.stdout.take().context("MCP process has no stdout")?;
        Ok(Self {
            state: Mutex::new(StdioState {
                _child: child,
                stdin,
                stdout: BufReader::new(stdout),
            }),
            next_id: AtomicI64::new(1),
        })
    }

    #[cfg(target_os = "android")]
    pub fn spawn(_config: &McpConfig) -> Result<Self> {
        Err(anyhow!("MCP stdio transport is unavailable on Android"))
    }

    async fn write_message(state: &mut StdioState, message: &Value) -> Result<()> {
        let mut encoded = serde_json::to_vec(message)?;
        encoded.push(b'\n');
        state.stdin.write_all(&encoded).await?;
        state.stdin.flush().await?;
        Ok(())
    }
}

#[async_trait]
impl McpRpcTransport for StdioClientTransport {
    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut state = self.state.lock().await;
        Self::write_message(
            &mut state,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        )
        .await?;
        loop {
            let mut line = String::new();
            if state.stdout.read_line(&mut line).await? == 0 {
                return Err(anyhow!("MCP stdio server disconnected"));
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let response: Value = serde_json::from_str(trimmed)
                .with_context(|| format!("Invalid MCP stdio response: {trimmed}"))?;
            if response.get("id").and_then(Value::as_i64) == Some(id) {
                return extract_jsonrpc_result(response, id);
            }
        }
    }

    async fn notify(&self, method: &str, params: Value) -> Result<()> {
        let mut state = self.state.lock().await;
        Self::write_message(
            &mut state,
            &json!({"jsonrpc": "2.0", "method": method, "params": params}),
        )
        .await
    }
}

fn extract_jsonrpc_result(response: Value, expected_id: i64) -> Result<Value> {
    if response.get("id").and_then(Value::as_i64) != Some(expected_id) {
        return Err(anyhow!("MCP response id did not match request"));
    }
    if let Some(error) = response.get("error") {
        return Err(anyhow!("MCP JSON-RPC error: {error}"));
    }
    response
        .get("result")
        .cloned()
        .ok_or_else(|| anyhow!("MCP response did not include result"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDescriptor {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_object_schema")]
    pub input_schema: Value,
    #[serde(default)]
    pub output_schema: Option<Value>,
    #[serde(default)]
    pub annotations: McpToolAnnotations,
}

fn default_object_schema() -> Value {
    json!({"type": "object"})
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolAnnotations {
    #[serde(default)]
    pub read_only_hint: bool,
    #[serde(default)]
    pub destructive_hint: bool,
    #[serde(default)]
    pub idempotent_hint: bool,
}

pub struct McpClient {
    server_name: String,
    transport: Arc<dyn McpRpcTransport>,
}

impl McpClient {
    pub fn new(server_name: impl Into<String>, transport: Arc<dyn McpRpcTransport>) -> Self {
        Self {
            server_name: server_name.into(),
            transport,
        }
    }

    pub fn from_config(config: &McpConfig) -> Result<Self> {
        let transport: Arc<dyn McpRpcTransport> = match config.transport {
            McpClientTransportKind::Stdio => Arc::new(StdioClientTransport::spawn(config)?),
            McpClientTransportKind::StreamableHttp => Arc::new(StreamableHttpTransport::new(
                config
                    .url
                    .clone()
                    .ok_or_else(|| anyhow!("MCP Streamable HTTP configuration requires a URL"))?,
                config.headers.clone(),
            )?),
        };
        Ok(Self::new(&config.name, transport))
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub async fn initialize(&self) -> Result<Value> {
        let result = self
            .transport
            .request(
                "initialize",
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": "rust-agent", "version": env!("CARGO_PKG_VERSION")}
                }),
            )
            .await?;
        self.transport
            .notify("notifications/initialized", json!({}))
            .await?;
        Ok(result)
    }

    pub async fn list_tools(&self) -> Result<Vec<McpToolDescriptor>> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let params = cursor
                .as_ref()
                .map(|cursor| json!({"cursor": cursor}))
                .unwrap_or_else(|| json!({}));
            let result = self.transport.request("tools/list", params).await?;
            let page = result
                .get("tools")
                .cloned()
                .ok_or_else(|| anyhow!("MCP tools/list result omitted tools"))?;
            tools.extend(serde_json::from_value::<Vec<McpToolDescriptor>>(page)?);
            cursor = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value> {
        self.transport
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await
    }
}

pub struct RemoteMcpTool {
    client: Arc<McpClient>,
    descriptor: McpToolDescriptor,
    spec: ToolSpec,
}

impl RemoteMcpTool {
    pub fn new(client: Arc<McpClient>, descriptor: McpToolDescriptor) -> Self {
        let name = normalized_mcp_tool_name(client.server_name(), &descriptor.name);
        let spec = ToolSpec {
            name,
            aliases: Vec::new(),
            description: descriptor.description.clone(),
            activity_description: format!("Calling MCP tool {}", descriptor.name),
            input_schema: descriptor.input_schema.clone(),
            output_schema: descriptor.output_schema.clone(),
            source: ToolSource::Mcp,
            // Even read-only remote calls cross a network boundary and ask by default.
            access: ToolAccess::Network,
            concurrency: if descriptor.annotations.read_only_hint {
                ToolConcurrency::Safe
            } else {
                ToolConcurrency::Serial
            },
            interrupt: InterruptBehavior::Cancel,
            path_fields: Vec::new(),
            max_result_chars: 12_000,
            render_kind: ToolRenderKind::Json,
            deferred: true,
            always_load: false,
            available: true,
        };
        Self {
            client,
            descriptor,
            spec,
        }
    }
}

#[async_trait]
impl Tool for RemoteMcpTool {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn description(&self) -> &str {
        &self.spec.description
    }

    fn input_schema(&self) -> Value {
        self.spec.input_schema.clone()
    }

    fn access(&self) -> ToolAccess {
        self.spec.access
    }

    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    async fn execute(&self, input: Value) -> std::result::Result<ToolOutput, ToolError> {
        let result = self
            .client
            .call_tool(&self.descriptor.name, input)
            .await
            .map_err(|error| ToolError {
                message: error.to_string(),
                code: Some("mcp_disconnect".into()),
            })?;
        if result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(ToolError {
                message: mcp_content_text(&result),
                code: Some("mcp_tool_error".into()),
            });
        }
        let mut metadata = HashMap::new();
        metadata.insert("mcp_server".into(), json!(self.client.server_name()));
        metadata.insert("mcp_tool".into(), json!(self.descriptor.name));
        if let Some(structured) = result.get("structuredContent") {
            metadata.insert("structured_content".into(), structured.clone());
        }
        Ok(ToolOutput {
            output_type: "mcp".into(),
            content: mcp_content_text(&result),
            metadata,
        })
    }
}

fn mcp_content_text(result: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(content) = result.get("content").and_then(Value::as_array) {
        for block in content {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        parts.push(text.to_string());
                    }
                }
                Some("resource") => {
                    if let Some(text) = block.pointer("/resource/text").and_then(Value::as_str) {
                        parts.push(text.to_string());
                    }
                }
                Some(kind) => parts.push(format!("[{kind} content]")),
                None => {}
            }
        }
    }
    if parts.is_empty() {
        result
            .get("structuredContent")
            .map(Value::to_string)
            .unwrap_or_default()
    } else {
        parts.join("\n")
    }
}

pub fn normalized_mcp_tool_name(server: &str, tool: &str) -> String {
    let server = safe_name(server);
    let tool = safe_name(tool);
    format!(
        "mcp__{}__{}",
        if server.is_empty() { "server" } else { &server },
        if tool.is_empty() { "tool" } else { &tool }
    )
}

fn safe_name(value: &str) -> String {
    let mut result = String::new();
    let mut last_was_separator = false;
    for character in value.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            result.push(character);
            last_was_separator = false;
        } else if !last_was_separator && !result.is_empty() {
            result.push('_');
            last_was_separator = true;
        }
    }
    result.trim_matches('_').to_string()
}

pub async fn discover_mcp_tools(configs: &[McpConfig]) -> Vec<Box<dyn Tool>> {
    let mut tools: Vec<Box<dyn Tool>> = Vec::new();
    for config in configs.iter().filter(|config| config.auto_start) {
        let client = match McpClient::from_config(config) {
            Ok(client) => Arc::new(client),
            Err(error) => {
                tracing::warn!(server = %config.name, "MCP client unavailable: {error}");
                continue;
            }
        };
        if let Err(error) = client.initialize().await {
            tracing::warn!(server = %config.name, "MCP initialize failed: {error}");
            continue;
        }
        match client.list_tools().await {
            Ok(descriptors) => {
                tools.extend(descriptors.into_iter().map(|descriptor| {
                    Box::new(RemoteMcpTool::new(client.clone(), descriptor)) as Box<dyn Tool>
                }));
            }
            Err(error) => tracing::warn!(server = %config.name, "MCP tools/list failed: {error}"),
        }
    }
    tools
}
