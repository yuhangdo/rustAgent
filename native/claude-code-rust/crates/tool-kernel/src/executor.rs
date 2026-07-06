use std::sync::Arc;
use std::time::Duration;

use agent_protocol::{ApprovalId, ApprovalRequest, Cancellation, ToolResult, ToolResultStatus};
use tokio::sync::Mutex;

use crate::{
    validate_json_input, ArtifactPort, ArtifactWrite, AuthorizationInput, PolicyDecision,
    ToolAuthorizer, ToolConcurrency, ToolExecutionContext, ToolExecutionOutcome, ToolExecutionPort,
    ToolExecutionRequest, ToolPathAccess, ToolRegistry, WorkspaceGrant,
};
use async_trait::async_trait;

struct NeverCancelled;
impl Cancellation for NeverCancelled {
    fn is_cancelled(&self) -> bool {
        false
    }
}

struct DisabledArtifactPort;

#[async_trait]
impl ArtifactPort for DisabledArtifactPort {
    async fn store(
        &self,
        _artifact: ArtifactWrite,
    ) -> Result<agent_protocol::ArtifactRef, agent_protocol::ToolError> {
        Err(agent_protocol::ToolError::new(
            "artifact_port_unavailable",
            "artifact storage is not configured",
        ))
    }
}

pub struct ToolExecutor {
    registry: Arc<ToolRegistry>,
    authorizer: Arc<dyn ToolAuthorizer>,
    workspace: WorkspaceGrant,
    cancellation: Arc<dyn Cancellation>,
    artifacts: Arc<dyn ArtifactPort>,
    timeout: Duration,
    serial_gate: Mutex<()>,
}

impl ToolExecutor {
    pub fn new(
        registry: Arc<ToolRegistry>,
        authorizer: Arc<dyn ToolAuthorizer>,
        workspace: WorkspaceGrant,
    ) -> Self {
        Self {
            registry,
            authorizer,
            workspace,
            cancellation: Arc::new(NeverCancelled),
            artifacts: Arc::new(DisabledArtifactPort),
            timeout: Duration::from_secs(120),
            serial_gate: Mutex::new(()),
        }
    }

    pub fn with_cancellation(mut self, cancellation: Arc<dyn Cancellation>) -> Self {
        self.cancellation = cancellation;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_artifact_port(mut self, artifacts: Arc<dyn ArtifactPort>) -> Self {
        self.artifacts = artifacts;
        self
    }

    pub async fn execute(&self, request: ToolExecutionRequest) -> ToolExecutionOutcome {
        let Some(tool) = self.registry.get(&request.tool_name) else {
            return completed_error(
                &request,
                ToolResultStatus::Error,
                "tool_not_found",
                "tool not found",
            );
        };
        let spec = tool.spec();
        if let Err(error) = validate_json_input(&spec.input_schema, &request.input) {
            return completed_error(&request, ToolResultStatus::Error, error.code, error.message);
        }
        let paths = match resolve_paths(&spec.path_fields, &request.input, &self.workspace) {
            Ok(paths) => paths,
            Err(error) => {
                return completed_error(
                    &request,
                    ToolResultStatus::Denied,
                    error.code,
                    error.message,
                )
            }
        };
        let authorization = AuthorizationInput {
            request_id: format!("{}:{}", request.run_id, request.tool_call_id),
            tool_name: spec.name.clone(),
            source: spec.source,
            access: tool.access_for_input(&request.input),
            paths,
            command: request
                .input
                .get("command")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            destination: request
                .input
                .get("destination")
                .or_else(|| request.input.get("url"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        };
        match self.authorizer.evaluate(&authorization) {
            PolicyDecision::Deny => {
                return completed_error(
                    &request,
                    ToolResultStatus::Denied,
                    "permission_denied",
                    "tool execution denied",
                )
            }
            PolicyDecision::Ask => {
                return ToolExecutionOutcome::AwaitingApproval(ApprovalRequest {
                    approval_id: ApprovalId::new(uuid::Uuid::new_v4().to_string()),
                    run_id: request.run_id,
                    tool_call_id: request.tool_call_id,
                    tool_name: spec.name,
                    input: request.input,
                })
            }
            PolicyDecision::Allow => {}
        }
        if self.cancellation.is_cancelled() {
            return completed_error(
                &request,
                ToolResultStatus::Cancelled,
                "tool_cancelled",
                "tool execution cancelled",
            );
        }
        let context = ToolExecutionContext {
            run_id: request.run_id.clone(),
            tool_call_id: request.tool_call_id.clone(),
            workspace: self.workspace.clone(),
            cancellation: self.cancellation.clone(),
        };
        let future = tool.execute(request.input.clone(), &context);
        let result = if spec.concurrency == ToolConcurrency::Safe {
            tokio::time::timeout(self.timeout, future).await
        } else {
            let _guard = self.serial_gate.lock().await;
            tokio::time::timeout(self.timeout, future).await
        };
        match result {
            Err(_) => completed_error(
                &request,
                ToolResultStatus::TimedOut,
                "tool_timeout",
                "tool execution timed out",
            ),
            Ok(Err(error)) => {
                completed_error(&request, ToolResultStatus::Error, error.code, error.message)
            }
            Ok(Ok(output)) => {
                let (model_output, artifacts) = match self
                    .budget_output(&request, &spec.name, output.content, spec.max_result_chars)
                    .await
                {
                    Ok(value) => value,
                    Err(error) => {
                        return completed_error(
                            &request,
                            ToolResultStatus::Error,
                            error.code,
                            error.message,
                        )
                    }
                };
                let mut result = ToolResult::success(request.tool_call_id, spec.name, model_output);
                result.data = output.data;
                result.metadata = output.metadata;
                result.artifacts = artifacts;
                ToolExecutionOutcome::Completed(result)
            }
        }
    }

    async fn budget_output(
        &self,
        request: &ToolExecutionRequest,
        tool_name: &str,
        output: String,
        max_chars: usize,
    ) -> Result<(String, Vec<agent_protocol::ArtifactRef>), agent_protocol::ToolError> {
        if output.chars().count() <= max_chars {
            return Ok((output, Vec::new()));
        }
        let artifact = self
            .artifacts
            .store(ArtifactWrite {
                run_id: request.run_id.clone(),
                tool_call_id: request.tool_call_id.clone(),
                suggested_name: format!("{tool_name}-output.txt"),
                media_type: "text/plain; charset=utf-8".to_string(),
                bytes: output.as_bytes().to_vec(),
            })
            .await?;
        let excerpt_chars = max_chars.saturating_sub(160);
        let excerpt = output.chars().take(excerpt_chars).collect::<String>();
        Ok((
            format!(
                "{excerpt}\n[output truncated; full result in artifact {}]",
                artifact.id
            ),
            vec![artifact],
        ))
    }
}

#[async_trait]
impl ToolExecutionPort for ToolExecutor {
    async fn execute(&self, request: ToolExecutionRequest) -> ToolExecutionOutcome {
        ToolExecutor::execute(self, request).await
    }
}

fn resolve_paths(
    fields: &[crate::ToolPathField],
    input: &serde_json::Value,
    workspace: &WorkspaceGrant,
) -> Result<Vec<String>, agent_protocol::ToolError> {
    let mut paths = Vec::new();
    for field in fields {
        if let Some(raw) = input.get(&field.field).and_then(serde_json::Value::as_str) {
            let path = match field.access {
                ToolPathAccess::Read => workspace.resolve_read(raw)?,
                ToolPathAccess::Write => workspace.resolve_write(raw)?,
            };
            paths.push(path.to_string_lossy().into_owned());
        }
    }
    Ok(paths)
}

fn completed_error(
    request: &ToolExecutionRequest,
    status: ToolResultStatus,
    code: impl Into<String>,
    message: impl Into<String>,
) -> ToolExecutionOutcome {
    ToolExecutionOutcome::Completed(ToolResult::error(
        request.tool_call_id.clone(),
        request.tool_name.clone(),
        status,
        code,
        message,
    ))
}
