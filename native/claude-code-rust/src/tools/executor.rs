use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use super::{
    validate_json_input, ArtifactStore, PendingToolApproval, PermissionDecision, PermissionPolicy,
    ToolConcurrency, ToolContentBlock, ToolPathAccess, ToolPermissionRequest, ToolRegistry,
    ToolResult, ToolResultStatus, WorkspaceGrant,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolExecutionRequest {
    pub run_id: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub input: Value,
}

impl ToolExecutionRequest {
    pub fn new(
        run_id: impl Into<String>,
        tool_call_id: impl Into<String>,
        tool_name: impl Into<String>,
        input: Value,
    ) -> Self {
        Self {
            run_id: run_id.into(),
            tool_call_id: tool_call_id.into(),
            tool_name: tool_name.into(),
            input,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum ToolExecutionOutcome {
    Completed(ToolResult),
    AwaitingApproval(PendingToolApproval),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolProgress {
    pub run_id: String,
    pub tool_call_id: String,
    pub message: String,
    pub completed: Option<u64>,
    pub total: Option<u64>,
}

pub trait ToolProgressSink: Send + Sync {
    fn emit(&self, _progress: ToolProgress) {}
}

pub struct NoopToolProgressSink;
impl ToolProgressSink for NoopToolProgressSink {}

pub trait ToolCancellation: Send + Sync {
    fn is_cancelled(&self) -> bool {
        false
    }
}

pub struct NoopToolCancellation;
impl ToolCancellation for NoopToolCancellation {}

#[derive(Clone)]
pub struct ToolExecutionContext {
    pub run_id: String,
    pub tool_call_id: String,
    pub workspace: WorkspaceGrant,
    pub artifacts: ArtifactStore,
    pub progress: Arc<dyn ToolProgressSink>,
    pub cancellation: Arc<dyn ToolCancellation>,
}

impl ToolExecutionContext {
    pub fn report_progress(
        &self,
        message: impl Into<String>,
        completed: Option<u64>,
        total: Option<u64>,
    ) {
        self.progress.emit(ToolProgress {
            run_id: self.run_id.clone(),
            tool_call_id: self.tool_call_id.clone(),
            message: message.into(),
            completed,
            total,
        });
    }
}

pub struct ToolExecutor<'a> {
    registry: &'a ToolRegistry,
    policy: &'a PermissionPolicy,
    workspace: WorkspaceGrant,
    artifacts: ArtifactStore,
    progress: Arc<dyn ToolProgressSink>,
    cancellation: Arc<dyn ToolCancellation>,
    serial_gate: Mutex<()>,
    timeout: Duration,
}

impl<'a> ToolExecutor<'a> {
    pub fn new(
        registry: &'a ToolRegistry,
        policy: &'a PermissionPolicy,
        workspace: WorkspaceGrant,
        artifacts: ArtifactStore,
    ) -> Self {
        Self {
            registry,
            policy,
            workspace,
            artifacts,
            progress: Arc::new(NoopToolProgressSink),
            cancellation: Arc::new(NoopToolCancellation),
            serial_gate: Mutex::new(()),
            timeout: Duration::from_secs(120),
        }
    }

    pub fn with_progress_sink(mut self, progress: Arc<dyn ToolProgressSink>) -> Self {
        self.progress = progress;
        self
    }

    pub fn with_cancellation(mut self, cancellation: Arc<dyn ToolCancellation>) -> Self {
        self.cancellation = cancellation;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub async fn execute(&self, request: ToolExecutionRequest) -> ToolExecutionOutcome {
        let Some(tool) = self.registry.get(&request.tool_name) else {
            return completed_error(
                &request,
                ToolResultStatus::Error,
                "tool_not_found",
                format!("Tool not found: {}", request.tool_name),
            );
        };
        let spec = tool.spec();

        if let Err(error) = validate_json_input(&spec.input_schema, &request.input) {
            return completed_error(
                &request,
                ToolResultStatus::Error,
                "invalid_tool_input",
                format!("{} at {}", error.message, error.path),
            );
        }

        let normalized_paths = match extract_paths(&spec, &request.input, &self.workspace) {
            Ok(paths) => paths,
            Err(message) => {
                return completed_error(
                    &request,
                    ToolResultStatus::Denied,
                    "workspace_boundary_violation",
                    message,
                )
            }
        };
        let permission_request = ToolPermissionRequest {
            request_id: format!("{}:{}", request.run_id, request.tool_call_id),
            tool_name: spec.name.clone(),
            source: spec.source,
            access: tool.access_for_input(&request.input),
            paths: normalized_paths,
            command: request
                .input
                .get("command")
                .and_then(Value::as_str)
                .map(str::to_owned),
            destination: request
                .input
                .get("destination")
                .or_else(|| request.input.get("url"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        };

        match self.policy.evaluate(&permission_request) {
            PermissionDecision::Ask => {
                return ToolExecutionOutcome::AwaitingApproval(PendingToolApproval::new(
                    &request.run_id,
                    &request.tool_call_id,
                    permission_request,
                    request.input,
                ));
            }
            PermissionDecision::Deny => {
                return completed_error(
                    &request,
                    ToolResultStatus::Denied,
                    "permission_denied",
                    "Tool execution denied by permission policy",
                );
            }
            PermissionDecision::Allow => {}
        }

        if self.cancellation.is_cancelled() {
            return completed_error(
                &request,
                ToolResultStatus::Cancelled,
                "tool_cancelled",
                "Tool execution cancelled",
            );
        }

        let context = ToolExecutionContext {
            run_id: request.run_id.clone(),
            tool_call_id: request.tool_call_id.clone(),
            workspace: self.workspace.clone(),
            artifacts: self.artifacts.clone(),
            progress: self.progress.clone(),
            cancellation: self.cancellation.clone(),
        };

        let output = if spec.concurrency == ToolConcurrency::Safe {
            tokio::time::timeout(
                self.timeout,
                tool.execute_with_context(request.input.clone(), &context),
            )
            .await
        } else {
            let _guard = self.serial_gate.lock().await;
            tokio::time::timeout(
                self.timeout,
                tool.execute_with_context(request.input.clone(), &context),
            )
            .await
        };

        let output = match output {
            Err(_) => {
                return completed_error(
                    &request,
                    ToolResultStatus::TimedOut,
                    "tool_timeout",
                    "Tool execution timed out",
                )
            }
            Ok(Err(error)) => {
                return completed_error(
                    &request,
                    ToolResultStatus::Error,
                    error.code.as_deref().unwrap_or("tool_execution_failed"),
                    error.message,
                )
            }
            Ok(Ok(output)) => output,
        };

        let data = serde_json::from_str::<Value>(&output.content).ok();
        if let Some(output_schema) = &spec.output_schema {
            let Some(value) = data.as_ref() else {
                return completed_error(
                    &request,
                    ToolResultStatus::Error,
                    "invalid_tool_output",
                    "Tool declared an output schema but did not return JSON",
                );
            };
            if let Err(error) = validate_json_input(output_schema, value) {
                return completed_error(
                    &request,
                    ToolResultStatus::Error,
                    "invalid_tool_output",
                    format!("{} at {}", error.message, error.path),
                );
            }
        }

        let (model_text, artifacts) = match budget_output(
            &self.artifacts,
            &request.run_id,
            &output.content,
            spec.max_result_chars,
        ) {
            Ok(value) => value,
            Err(error) => {
                return completed_error(
                    &request,
                    ToolResultStatus::Error,
                    "artifact_store_failed",
                    error.to_string(),
                )
            }
        };

        ToolExecutionOutcome::Completed(ToolResult {
            tool_call_id: request.tool_call_id,
            tool_name: spec.name,
            status: ToolResultStatus::Success,
            content: vec![ToolContentBlock::Text(output.content)],
            model_text,
            data,
            error_code: None,
            metadata: output.metadata,
            artifacts,
        })
    }
}

fn extract_paths(
    spec: &super::ToolSpec,
    input: &Value,
    workspace: &WorkspaceGrant,
) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    for path_field in &spec.path_fields {
        let pointer = format!("/{}", path_field.field.replace('.', "/"));
        let Some(value) = input.pointer(&pointer) else {
            continue;
        };
        let values: Vec<&str> = match value {
            Value::String(path) => vec![path],
            Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
            _ => {
                return Err(format!(
                    "Path field '{}' must be a string or array",
                    path_field.field
                ))
            }
        };
        for value in values {
            let normalized = match path_field.access {
                ToolPathAccess::Read => workspace.resolve_read(value),
                ToolPathAccess::Write => workspace.resolve_write(value),
            }
            .map_err(|error| error.to_string())?;
            paths.push(normalized.to_string_lossy().into_owned());
        }
    }
    Ok(paths)
}

fn budget_output(
    artifacts: &ArtifactStore,
    run_id: &str,
    content: &str,
    max_chars: usize,
) -> std::io::Result<(String, Vec<super::ArtifactRef>)> {
    if content.chars().count() <= max_chars {
        return Ok((content.to_owned(), Vec::new()));
    }
    let artifact = artifacts.write_text(run_id, content)?;
    let preview = content.chars().take(max_chars).collect();
    Ok((preview, vec![artifact]))
}

fn completed_error(
    request: &ToolExecutionRequest,
    status: ToolResultStatus,
    code: impl Into<String>,
    message: impl Into<String>,
) -> ToolExecutionOutcome {
    ToolExecutionOutcome::Completed(ToolResult::error(
        &request.tool_call_id,
        &request.tool_name,
        status,
        code,
        message,
    ))
}
