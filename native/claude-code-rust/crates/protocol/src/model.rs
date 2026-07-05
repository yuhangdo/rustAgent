use std::pin::Pin;

use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};

use crate::{AgentError, Message, RunId, ToolCallId, TurnId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    AnthropicNative,
    OpenAICompatible,
    OpenRouterCompatible,
    GeminiCompatible,
}

pub fn provider_kind_for_base_url(base_url: &str) -> ProviderKind {
    let normalized = base_url.to_ascii_lowercase();
    if normalized.contains("anthropic.com") {
        ProviderKind::AnthropicNative
    } else if normalized.contains("openrouter.ai") {
        ProviderKind::OpenRouterCompatible
    } else if normalized.contains("generativelanguage")
        || normalized.contains("googleapis.com")
        || normalized.contains("gemini")
    {
        ProviderKind::GeminiCompatible
    } else {
        ProviderKind::OpenAICompatible
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelToolCall {
    pub id: ToolCallId,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cost_usd: f64,
}

impl Usage {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProfile {
    pub provider: String,
    pub context_window: usize,
    pub max_output_tokens: usize,
    pub supports_prompt_cache: bool,
    pub supports_reasoning: bool,
}

impl ModelProfile {
    pub fn new(
        provider: impl Into<String>,
        context_window: usize,
        max_output_tokens: usize,
    ) -> Self {
        Self {
            provider: provider.into(),
            context_window,
            max_output_tokens,
            supports_prompt_cache: false,
            supports_reasoning: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRequest {
    pub run_id: RunId,
    pub turn_id: TurnId,
    pub model: String,
    pub system: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDefinition>,
    pub max_output_tokens: usize,
    pub temperature: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    Stop,
    ToolUse,
    Length,
    Cancelled,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ModelEvent {
    TextDelta(String),
    ReasoningDelta(String),
    ToolCall(ModelToolCall),
    Usage(Usage),
    Finished(FinishReason),
}

pub type ModelEventStream =
    Pin<Box<dyn Stream<Item = Result<ModelEvent, AgentError>> + Send + 'static>>;

#[async_trait]
pub trait ModelGateway: Send + Sync {
    fn profile(&self) -> ModelProfile;

    async fn stream(&self, request: ModelRequest) -> Result<ModelEventStream, AgentError>;
}
