use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};

use agent_config::McpConfig;
use agent_protocol::ToolError;
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, RwLock};

use crate::MCP_PROTOCOL_VERSION;

#[async_trait]
pub trait McpTransport: Send + Sync {
    async fn request(&self, method: &str, params: Value) -> Result<Value, ToolError>;
    async fn notify(&self, method: &str, params: Value) -> Result<(), ToolError>;
}

pub struct StreamableHttpTransport {
    client: reqwest::Client,
    url: String,
    headers: HashMap<String, String>,
    session_id: RwLock<Option<String>>,
    next_id: AtomicI64,
}

impl StreamableHttpTransport {
    pub fn new(
        url: impl Into<String>,
        headers: HashMap<String, String>,
    ) -> Result<Self, ToolError> {
        let url = url.into();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(error("invalid_mcp_url", "MCP URL must use http or https"));
        }
        Ok(Self {
            client: reqwest::Client::new(),
            url,
            headers,
            session_id: RwLock::new(None),
            next_id: AtomicI64::new(1),
        })
    }

    async fn send(&self, payload: Value) -> Result<Option<Value>, ToolError> {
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
        let response = request
            .send()
            .await
            .map_err(http_error)?
            .error_for_status()
            .map_err(http_error)?;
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
        let is_sse = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.to_ascii_lowercase().contains("text/event-stream"));
        let body = response.text().await.map_err(http_error)?;
        if is_sse {
            parse_sse(&body).map(Some)
        } else {
            serde_json::from_str(&body).map(Some).map_err(json_error)
        }
    }
}

#[async_trait]
impl McpTransport for StreamableHttpTransport {
    async fn request(&self, method: &str, params: Value) -> Result<Value, ToolError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let response = self
            .send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?
            .ok_or_else(|| {
                error(
                    "mcp_missing_response",
                    "server accepted request without response",
                )
            })?;
        extract_result(response, id)
    }

    async fn notify(&self, method: &str, params: Value) -> Result<(), ToolError> {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .await?;
        Ok(())
    }
}

struct StdioState {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

pub struct StdioTransport {
    state: Mutex<StdioState>,
    next_id: AtomicI64,
}

impl StdioTransport {
    pub fn spawn(config: &McpConfig) -> Result<Self, ToolError> {
        if config.command.trim().is_empty() {
            return Err(error("invalid_mcp_command", "MCP command is empty"));
        }
        let mut command = Command::new(&config.command);
        command
            .args(&config.args)
            .envs(&config.env)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        if let Some(cwd) = &config.cwd {
            command.current_dir(cwd);
        }
        let mut child = command.spawn().map_err(io_error)?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| error("mcp_stdio", "child has no stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| error("mcp_stdio", "child has no stdout"))?;
        Ok(Self {
            state: Mutex::new(StdioState {
                _child: child,
                stdin,
                stdout: BufReader::new(stdout),
            }),
            next_id: AtomicI64::new(1),
        })
    }

    async fn send(
        &self,
        payload: &Value,
        expected_id: Option<i64>,
    ) -> Result<Option<Value>, ToolError> {
        let mut state = self.state.lock().await;
        let mut line = serde_json::to_string(payload).map_err(json_error)?;
        line.push('\n');
        state
            .stdin
            .write_all(line.as_bytes())
            .await
            .map_err(io_error)?;
        state.stdin.flush().await.map_err(io_error)?;
        let Some(expected_id) = expected_id else {
            return Ok(None);
        };
        loop {
            let mut response = String::new();
            if state
                .stdout
                .read_line(&mut response)
                .await
                .map_err(io_error)?
                == 0
            {
                return Err(error("mcp_eof", "MCP process closed stdout"));
            }
            let value: Value = serde_json::from_str(response.trim()).map_err(json_error)?;
            if value.get("id").and_then(Value::as_i64) == Some(expected_id) {
                return Ok(Some(value));
            }
        }
    }
}

#[async_trait]
impl McpTransport for StdioTransport {
    async fn request(&self, method: &str, params: Value) -> Result<Value, ToolError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let response = self
            .send(
                &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
                Some(id),
            )
            .await?
            .ok_or_else(|| error("mcp_missing_response", "missing stdio response"))?;
        extract_result(response, id)
    }
    async fn notify(&self, method: &str, params: Value) -> Result<(), ToolError> {
        self.send(
            &json!({"jsonrpc": "2.0", "method": method, "params": params}),
            None,
        )
        .await?;
        Ok(())
    }
}

fn extract_result(response: Value, id: i64) -> Result<Value, ToolError> {
    if response.get("id").and_then(Value::as_i64) != Some(id) {
        return Err(error("mcp_response_id", "JSON-RPC response id mismatch"));
    }
    if let Some(value) = response.get("result") {
        return Ok(value.clone());
    }
    let message = response
        .get("error")
        .and_then(|value| value.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("MCP request failed");
    Err(error("mcp_remote_error", message))
}

fn parse_sse(body: &str) -> Result<Value, ToolError> {
    body.lines()
        .find_map(|line| {
            line.strip_prefix("data:")
                .map(str::trim)
                .filter(|data| !data.is_empty())
        })
        .ok_or_else(|| error("mcp_sse_empty", "SSE response contained no data"))
        .and_then(|data| serde_json::from_str(data).map_err(json_error))
}

fn error(code: impl Into<String>, message: impl Into<String>) -> ToolError {
    ToolError::new(code, message)
}
fn io_error(value: std::io::Error) -> ToolError {
    error("mcp_io", value.to_string())
}
fn json_error(value: serde_json::Error) -> ToolError {
    error("mcp_json", value.to_string())
}
fn http_error(value: reqwest::Error) -> ToolError {
    error("mcp_http", value.to_string())
}
