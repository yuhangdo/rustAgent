use std::collections::BTreeMap;
use std::sync::Arc;

use agent_protocol::{
    ApprovalRequest, ArtifactRef, Cancellation, RunId, ToolCallId, ToolError, ToolResult,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::WorkspaceGrant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolAccess {
    ReadOnly,
    Write,
    Destructive,
    Network,
    ExternalSideEffect,
    Internal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    Builtin,
    Mcp,
    Plugin,
    Internal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolConcurrency {
    Safe,
    Serial,
    SerialPerPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolPathAccess {
    Read,
    Write,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPathField {
    pub field: String,
    pub access: ToolPathAccess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Option<Value>,
    pub source: ToolSource,
    pub access: ToolAccess,
    pub concurrency: ToolConcurrency,
    pub path_fields: Vec<ToolPathField>,
    pub max_result_chars: usize,
    pub deferred: bool,
}

impl ToolSpec {
    pub fn read_only(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            description: description.into(),
            input_schema,
            output_schema: None,
            source: ToolSource::Builtin,
            access: ToolAccess::ReadOnly,
            concurrency: ToolConcurrency::Safe,
            path_fields: Vec::new(),
            max_result_chars: 12_000,
            deferred: false,
        }
    }

    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    pub fn with_access(mut self, access: ToolAccess) -> Self {
        self.access = access;
        self
    }

    pub fn with_path_field(mut self, field: impl Into<String>, access: ToolPathAccess) -> Self {
        self.path_fields.push(ToolPathField {
            field: field.into(),
            access,
        });
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolExecutionRequest {
    pub run_id: RunId,
    pub tool_call_id: ToolCallId,
    pub tool_name: String,
    pub input: Value,
}

impl ToolExecutionRequest {
    pub fn new(
        run_id: RunId,
        tool_call_id: ToolCallId,
        tool_name: impl Into<String>,
        input: Value,
    ) -> Self {
        Self {
            run_id,
            tool_call_id,
            tool_name: tool_name.into(),
            input,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolExecutionOutcome {
    Completed(ToolResult),
    AwaitingApproval(ApprovalRequest),
}

#[async_trait]
pub trait ToolExecutionPort: Send + Sync {
    async fn execute(&self, request: ToolExecutionRequest) -> ToolExecutionOutcome;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactWrite {
    pub run_id: RunId,
    pub tool_call_id: ToolCallId,
    pub suggested_name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

#[async_trait]
pub trait ArtifactPort: Send + Sync {
    async fn store(&self, artifact: ArtifactWrite) -> Result<ArtifactRef, ToolError>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub content: String,
    pub data: Option<Value>,
    pub metadata: BTreeMap<String, Value>,
}

impl ToolOutput {
    pub fn text(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            data: None,
            metadata: BTreeMap::new(),
        }
    }

    pub fn json(value: Value) -> Self {
        Self {
            content: value.to_string(),
            data: Some(value),
            metadata: BTreeMap::new(),
        }
    }
}

#[derive(Clone)]
pub struct ToolExecutionContext {
    pub run_id: RunId,
    pub tool_call_id: ToolCallId,
    pub workspace: WorkspaceGrant,
    pub cancellation: Arc<dyn Cancellation>,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;

    async fn execute(
        &self,
        input: Value,
        context: &ToolExecutionContext,
    ) -> Result<ToolOutput, ToolError>;

    fn access_for_input(&self, _input: &Value) -> ToolAccess {
        self.spec().access
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDecision {
    Allow,
    Ask,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationInput {
    pub request_id: String,
    pub tool_name: String,
    pub source: ToolSource,
    pub access: ToolAccess,
    pub paths: Vec<String>,
    pub command: Option<String>,
    pub destination: Option<String>,
}

pub trait ToolAuthorizer: Send + Sync {
    fn evaluate(&self, input: &AuthorizationInput) -> PolicyDecision;
}
