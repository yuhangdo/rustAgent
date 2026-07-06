//! API Module - OpenAI/DeepSeek compatible API Client

use agent_config::Settings;
pub use agent_config::{
    openrouter_headers_for, GEMINI_API_KEY_ENV, OPENROUTER_API_KEY_ENV, OPENROUTER_DEFAULT_TITLE,
    OPENROUTER_HTTP_REFERER_ENV, OPENROUTER_X_TITLE_ENV,
};
use agent_protocol::{
    provider_kind_for_base_url, AgentError, FinishReason, GatewayError, Message, MessageRole,
    ModelEvent, ModelEventStream, ModelGateway, ModelProfile, ModelRequest,
    ModelToolCall as ProtocolToolCall, ProviderKind, ToolCallId,
    ToolDefinition as ProtocolToolDefinition, Usage as ProtocolUsage,
};
use async_trait::async_trait;
use futures::stream;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

use crate::wire::*;
use crate::{GatewayClientError, GatewayResult};

pub const DEFAULT_MAX_OUTPUT_TOKENS: usize = 8_000;
pub const SLOT_RETRY_MAX_TOKENS: usize = 64_000;

#[derive(Clone)]
pub struct ApiClient {
    settings: Settings,
    http_client: std::sync::Arc<Client>,
}

impl ApiClient {
    pub fn new(settings: Settings) -> Self {
        let mut builder = Client::builder().timeout(Duration::from_secs(settings.api.timeout));
        if let Some(proxy_url) = settings.api.get_proxy_url() {
            if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
                builder = builder.proxy(proxy);
            }
        }
        let http_client = builder.build().unwrap_or_default();

        Self {
            settings,
            http_client: std::sync::Arc::new(http_client),
        }
    }

    pub fn get_api_key(&self) -> Option<String> {
        self.settings.api.get_api_key()
    }

    pub fn get_base_url(&self) -> String {
        self.settings.api.get_base_url()
    }

    pub fn get_model(&self) -> &str {
        &self.settings.model
    }

    pub fn streaming_enabled(&self) -> bool {
        self.settings.api.streaming
    }

    pub fn beta_headers(&self) -> &[String] {
        &self.settings.api.beta_headers
    }

    pub fn timeout_seconds(&self) -> u64 {
        self.settings.api.timeout
    }

    pub fn provider_kind(&self) -> ProviderKind {
        provider_kind_for_base_url(&self.get_base_url())
    }

    pub fn openrouter_headers(&self) -> Vec<(&'static str, String)> {
        self.settings.api.openrouter_headers()
    }

    pub fn blocking_http_client(&self) -> reqwest::blocking::Client {
        let mut builder = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(self.settings.api.timeout));
        if let Some(proxy_url) = self.settings.api.get_proxy_url() {
            if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
                builder = builder.proxy(proxy);
            }
        }
        builder.build().unwrap_or_default()
    }

    pub async fn chat(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
    ) -> GatewayResult<ChatResponse> {
        self.chat_with_overrides_and_metadata(messages, tools, None, None, None, None)
            .await
    }

    pub async fn chat_with_overrides(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model_override: Option<&str>,
        max_tokens_override: Option<usize>,
        temperature_override: Option<f32>,
    ) -> GatewayResult<ChatResponse> {
        self.chat_with_overrides_and_metadata(
            messages,
            tools,
            model_override,
            max_tokens_override,
            temperature_override,
            None,
        )
        .await
    }

    pub async fn chat_with_overrides_and_metadata(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model_override: Option<&str>,
        max_tokens_override: Option<usize>,
        temperature_override: Option<f32>,
        prompt_cache_metadata: Option<&PromptCacheMetadata>,
    ) -> GatewayResult<ChatResponse> {
        let resolved_model = self
            .settings
            .api
            .get_model_id(model_override.unwrap_or(self.settings.model.as_str()));
        let response = self
            .send_chat_request(
                messages,
                tools,
                &resolved_model,
                max_tokens_override.unwrap_or(self.settings.api.max_tokens),
                temperature_override.unwrap_or(0.7),
                false,
                prompt_cache_metadata,
                None,
            )
            .await?;
        self.parse_chat_response(response, self.provider_kind())
            .await
    }

    pub async fn chat_stream(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
    ) -> GatewayResult<reqwest::Response> {
        self.chat_stream_with_metadata(messages, tools, None).await
    }

    pub async fn chat_stream_with_metadata(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        prompt_cache_metadata: Option<&PromptCacheMetadata>,
    ) -> GatewayResult<reqwest::Response> {
        let resolved_model = self.settings.api.get_model_id(&self.settings.model);
        self.send_chat_request(
            messages,
            tools,
            &resolved_model,
            self.settings.api.max_tokens,
            0.7,
            true,
            prompt_cache_metadata,
            None,
        )
        .await
    }

    pub async fn chat_stream_with_reasoning(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        reasoning: Option<ChatReasoningOptions>,
    ) -> GatewayResult<reqwest::Response> {
        let resolved_model = self.settings.api.get_model_id(&self.settings.model);
        self.send_chat_request(
            messages,
            tools,
            &resolved_model,
            self.settings.api.max_tokens,
            0.7,
            true,
            None,
            reasoning,
        )
        .await
    }

    pub async fn chat_with_slot_strategy(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model_override: Option<&str>,
        temperature_override: Option<f32>,
    ) -> GatewayResult<SlotStrategyResponse> {
        self.chat_with_slot_strategy_and_metadata(
            messages,
            tools,
            model_override,
            temperature_override,
            None,
        )
        .await
    }

    pub async fn chat_with_slot_strategy_and_metadata(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model_override: Option<&str>,
        temperature_override: Option<f32>,
        prompt_cache_metadata: Option<&PromptCacheMetadata>,
    ) -> GatewayResult<SlotStrategyResponse> {
        let resolved_model = self
            .settings
            .api
            .get_model_id(model_override.unwrap_or(self.settings.model.as_str()));
        let initial_max_tokens = self.settings.api.max_tokens.min(DEFAULT_MAX_OUTPUT_TOKENS);
        let first = self
            .chat_with_overrides_and_metadata(
                messages.clone(),
                tools.clone(),
                Some(&resolved_model),
                Some(initial_max_tokens),
                temperature_override,
                prompt_cache_metadata,
            )
            .await?;

        if should_retry_with_large_output(&first) {
            let retry = self
                .chat_with_overrides_and_metadata(
                    messages,
                    tools,
                    Some(&resolved_model),
                    Some(SLOT_RETRY_MAX_TOKENS),
                    temperature_override,
                    prompt_cache_metadata,
                )
                .await?;
            Ok(SlotStrategyResponse {
                response: retry,
                used_max_tokens: SLOT_RETRY_MAX_TOKENS,
                retried_with_large_slot: true,
            })
        } else {
            Ok(SlotStrategyResponse {
                response: first,
                used_max_tokens: initial_max_tokens,
                retried_with_large_slot: false,
            })
        }
    }

    pub async fn count_tokens(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model_override: Option<&str>,
    ) -> GatewayResult<Option<usize>> {
        self.count_tokens_with_metadata(messages, tools, model_override, None)
            .await
    }

    pub async fn count_tokens_with_metadata(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model_override: Option<&str>,
        prompt_cache_metadata: Option<&PromptCacheMetadata>,
    ) -> GatewayResult<Option<usize>> {
        if self.provider_kind() != ProviderKind::AnthropicNative {
            return Ok(None);
        }

        let resolved_model = self
            .settings
            .api
            .get_model_id(model_override.unwrap_or(self.settings.model.as_str()));
        let api_key = self
            .get_api_key()
            .ok_or_else(|| GatewayClientError::new("missing_api_key", "API key not configured"))?;
        let request = build_anthropic_count_tokens_request(
            &resolved_model,
            messages,
            tools,
            cache_enabled(),
            prompt_cache_metadata,
        )?;
        let url = build_anthropic_count_tokens_url(&self.get_base_url());
        let mut request_builder = self
            .http_client
            .post(&url)
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .header("Content-Type", "application/json");
        if !self.settings.api.beta_headers.is_empty() {
            request_builder =
                request_builder.header("anthropic-beta", self.settings.api.beta_headers.join(","));
        }

        let response = request_builder.json(&request).send().await?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(GatewayClientError::new(
                "api_error",
                format!("API error ({status}): {body}"),
            ));
        }

        let parsed: AnthropicCountTokensResponse = response.json().await?;
        Ok(Some(parsed.input_tokens))
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_chat_request(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model: &str,
        max_tokens: usize,
        temperature: f32,
        stream: bool,
        prompt_cache_metadata: Option<&PromptCacheMetadata>,
        reasoning: Option<ChatReasoningOptions>,
    ) -> GatewayResult<reqwest::Response> {
        match self.provider_kind() {
            ProviderKind::AnthropicNative => {
                self.send_anthropic_request(
                    messages,
                    tools,
                    model,
                    max_tokens,
                    temperature,
                    stream,
                    prompt_cache_metadata,
                )
                .await
            }
            ProviderKind::OpenAICompatible
            | ProviderKind::OpenRouterCompatible
            | ProviderKind::GeminiCompatible => {
                let request = ChatRequest {
                    model: model.to_string(),
                    messages,
                    max_tokens,
                    stream,
                    temperature,
                    tools,
                    reasoning,
                };
                self.send_openai_compatible_request(&request, stream).await
            }
        }
    }

    async fn send_openai_compatible_request(
        &self,
        request: &ChatRequest,
        stream: bool,
    ) -> GatewayResult<reqwest::Response> {
        let api_key = self
            .get_api_key()
            .ok_or_else(|| GatewayClientError::new("missing_api_key", "API key not configured"))?;
        let url = build_chat_completions_url(&self.get_base_url());
        let mut request_builder = self
            .http_client
            .post(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json");
        if stream {
            request_builder = request_builder.header("Accept", "text/event-stream");
        }
        for (name, value) in self.openrouter_headers() {
            request_builder = request_builder.header(name, value);
        }

        let response = request_builder.json(request).send().await?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(GatewayClientError::new(
                "api_error",
                format!("API error ({status}): {body}"),
            ));
        }

        Ok(response)
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_anthropic_request(
        &self,
        messages: Vec<ChatMessage>,
        tools: Option<Vec<ToolDefinition>>,
        model: &str,
        max_tokens: usize,
        temperature: f32,
        stream: bool,
        prompt_cache_metadata: Option<&PromptCacheMetadata>,
    ) -> GatewayResult<reqwest::Response> {
        let api_key = self
            .get_api_key()
            .ok_or_else(|| GatewayClientError::new("missing_api_key", "API key not configured"))?;
        let url = build_anthropic_messages_url(&self.get_base_url());
        let request = build_anthropic_messages_request(
            model,
            messages,
            tools,
            max_tokens,
            temperature,
            stream,
            cache_enabled(),
            prompt_cache_metadata,
        )?;
        let mut request_builder = self
            .http_client
            .post(&url)
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .header("Content-Type", "application/json");
        if stream {
            request_builder = request_builder.header("Accept", "text/event-stream");
        }
        if !self.settings.api.beta_headers.is_empty() {
            request_builder =
                request_builder.header("anthropic-beta", self.settings.api.beta_headers.join(","));
        }

        let response = request_builder.json(&request).send().await?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(GatewayClientError::new(
                "api_error",
                format!("API error ({status}): {body}"),
            ));
        }

        Ok(response)
    }

    async fn parse_chat_response(
        &self,
        response: reqwest::Response,
        provider_kind: ProviderKind,
    ) -> GatewayResult<ChatResponse> {
        match provider_kind {
            ProviderKind::AnthropicNative => {
                let anthropic: AnthropicMessageResponse = response.json().await?;
                Ok(anthropic_response_to_chat_response(anthropic))
            }
            ProviderKind::OpenAICompatible
            | ProviderKind::OpenRouterCompatible
            | ProviderKind::GeminiCompatible => {
                let chat_response: ChatResponse = response.json().await?;
                Ok(chat_response)
            }
        }
    }
}

#[async_trait]
impl ModelGateway for ApiClient {
    fn profile(&self) -> ModelProfile {
        let provider = match self.provider_kind() {
            ProviderKind::AnthropicNative => "anthropic",
            ProviderKind::OpenAICompatible => "openai-compatible",
            ProviderKind::OpenRouterCompatible => "openrouter",
            ProviderKind::GeminiCompatible => "gemini",
        };
        let mut profile = ModelProfile::new(provider, 200_000, self.settings.api.max_tokens);
        profile.supports_prompt_cache =
            matches!(self.provider_kind(), ProviderKind::AnthropicNative);
        profile.supports_reasoning = true;
        profile
    }

    async fn stream(&self, request: ModelRequest) -> Result<ModelEventStream, AgentError> {
        let mut messages = Vec::with_capacity(request.messages.len() + 1);
        if !request.system.is_empty() {
            messages.push(ChatMessage::system(request.system));
        }
        messages.extend(request.messages.into_iter().map(protocol_message_to_wire));

        let tools = (!request.tools.is_empty()).then(|| {
            request
                .tools
                .into_iter()
                .map(protocol_tool_to_wire)
                .collect()
        });
        let response = self
            .chat_with_overrides(
                messages,
                tools,
                Some(&request.model),
                Some(request.max_output_tokens),
                Some(request.temperature),
            )
            .await
            .map_err(|error| {
                AgentError::Gateway(GatewayError::new("request_failed", error.to_string()))
            })?;

        let mut events = Vec::new();
        let finish_reason = if let Some(choice) = response.choices.into_iter().next() {
            if let Some(reasoning) = choice
                .message
                .reasoning_content
                .filter(|value| !value.is_empty())
            {
                events.push(Ok(ModelEvent::ReasoningDelta(reasoning)));
            }
            if let Some(content) = choice.message.content.filter(|value| !value.is_empty()) {
                events.push(Ok(ModelEvent::TextDelta(content)));
            }
            if let Some(tool_calls) = choice.message.tool_calls {
                events.extend(
                    tool_calls
                        .into_iter()
                        .map(|call| Ok(ModelEvent::ToolCall(wire_tool_call_to_protocol(call)))),
                );
            }
            finish_reason_from_wire(choice.finish_reason.as_deref())
        } else {
            FinishReason::Other("missing_choice".to_string())
        };
        if let Some(usage) = response.usage {
            events.push(Ok(ModelEvent::Usage(ProtocolUsage {
                input_tokens: usage.prompt_tokens as u64,
                output_tokens: usage.completion_tokens as u64,
                ..ProtocolUsage::default()
            })));
        }
        events.push(Ok(ModelEvent::Finished(finish_reason)));
        Ok(Box::pin(stream::iter(events)))
    }
}

fn protocol_message_to_wire(message: Message) -> ChatMessage {
    ChatMessage {
        role: match message.role {
            MessageRole::System => "system",
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
            MessageRole::Tool => "tool",
        }
        .to_string(),
        content: Some(message.content),
        reasoning_content: message.reasoning,
        tool_calls: (!message.tool_calls.is_empty()).then(|| {
            message
                .tool_calls
                .into_iter()
                .map(|call| ToolCall {
                    id: call.id.into_inner(),
                    r#type: "function".to_string(),
                    function: ToolCallFunction {
                        name: call.name,
                        arguments: call.arguments.to_string(),
                    },
                })
                .collect()
        }),
        tool_call_id: message.tool_call_id.map(ToolCallId::into_inner),
    }
}

fn protocol_tool_to_wire(tool: ProtocolToolDefinition) -> ToolDefinition {
    ToolDefinition::new(tool.name, tool.description, tool.input_schema)
}

fn wire_tool_call_to_protocol(call: ToolCall) -> ProtocolToolCall {
    let arguments = serde_json::from_str(&call.function.arguments)
        .unwrap_or(Value::String(call.function.arguments));
    ProtocolToolCall {
        id: ToolCallId::new(call.id),
        name: call.function.name,
        arguments,
    }
}

fn finish_reason_from_wire(reason: Option<&str>) -> FinishReason {
    match reason {
        Some("stop" | "end_turn") | None => FinishReason::Stop,
        Some("tool_calls" | "tool_use") => FinishReason::ToolUse,
        Some("length" | "max_tokens") => FinishReason::Length,
        Some("cancelled") => FinishReason::Cancelled,
        Some(other) => FinishReason::Other(other.to_string()),
    }
}
