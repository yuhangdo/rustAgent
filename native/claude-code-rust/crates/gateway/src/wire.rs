use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::client::ApiClient;
use crate::GatewayResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub r#type: String,
    pub function: ToolFunction,
}

impl ToolDefinition {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: serde_json::Value,
    ) -> Self {
        Self {
            r#type: "function".to_string(),
            function: ToolFunction {
                name: name.into(),
                description: description.into(),
                parameters,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFunction {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub r#type: String,
    pub function: ToolCallFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallFunction {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: Option<String>,
    #[serde(
        default,
        alias = "reasoningContent",
        skip_serializing_if = "Option::is_none"
    )]
    pub reasoning_content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiPromptCacheScope {
    None,
    Global,
    Org,
}

#[derive(Debug, Clone)]
pub struct ApiPromptCacheTextBlock {
    pub text: String,
    pub cache_scope: ApiPromptCacheScope,
}

#[derive(Debug, Clone)]
pub struct PromptCacheMetadata {
    pub system_blocks: Vec<ApiPromptCacheTextBlock>,
    pub prepended_user_context_blocks: Vec<ApiPromptCacheTextBlock>,
    pub explicit_tool_cache_breakpoint: bool,
    pub top_level_auto_cache: bool,
}

impl ChatMessage {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: Some(content.into()),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: Some(content.into()),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn assistant_with_tools(tool_calls: Vec<ToolCall>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: None,
            reasoning_content: None,
            tool_calls: Some(tool_calls),
            tool_call_id: None,
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: Some(content.into()),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(content.into()),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ChatRequest {
    pub(crate) model: String,
    pub(crate) messages: Vec<ChatMessage>,
    pub(crate) max_tokens: usize,
    pub(crate) stream: bool,
    pub(crate) temperature: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tools: Option<Vec<ToolDefinition>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reasoning: Option<ChatReasoningOptions>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatReasoningOptions {
    pub effort: String,
    pub exclude: bool,
}

impl ChatReasoningOptions {
    pub fn new(effort: impl Into<String>) -> Self {
        Self {
            effort: effort.into(),
            exclude: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatResponse {
    pub id: String,
    pub object: String,
    pub created: i64,
    pub model: String,
    pub choices: Vec<Choice>,
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Choice {
    pub index: i32,
    pub message: ChatMessage,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub total_tokens: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StreamChunk {
    pub id: String,
    pub object: String,
    pub created: i64,
    pub model: String,
    pub choices: Vec<StreamChoice>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StreamChoice {
    pub index: i32,
    pub delta: Delta,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Delta {
    pub role: Option<String>,
    pub content: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SlotStrategyResponse {
    pub response: ChatResponse,
    pub used_max_tokens: usize,
    pub retried_with_large_slot: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AnthropicMessagesRequest {
    model: String,
    max_tokens: usize,
    messages: Vec<AnthropicMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<Vec<AnthropicSystemBlock>>,
    stream: bool,
    temperature: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<AnthropicToolDefinition>>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AnthropicCountTokensRequest {
    model: String,
    messages: Vec<AnthropicMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<Vec<AnthropicSystemBlock>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<AnthropicToolDefinition>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AnthropicCacheControl {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Clone, Serialize)]
struct AnthropicToolDefinition {
    name: String,
    description: String,
    input_schema: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_control: Option<AnthropicCacheControl>,
}

#[derive(Debug, Clone, Serialize)]
struct AnthropicSystemBlock {
    #[serde(rename = "type")]
    kind: String,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_control: Option<AnthropicCacheControl>,
}

#[derive(Debug, Clone, Serialize)]
struct AnthropicMessage {
    role: String,
    content: Vec<AnthropicContentBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum AnthropicContentBlock {
    Text {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<AnthropicCacheControl>,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<AnthropicCacheControl>,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<AnthropicCacheControl>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AnthropicCountTokensResponse {
    pub(crate) input_tokens: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AnthropicMessageResponse {
    id: String,
    model: String,
    #[serde(default)]
    content: Vec<Value>,
    #[serde(default)]
    stop_reason: Option<String>,
    #[serde(default)]
    usage: Option<AnthropicUsageResponse>,
}

#[derive(Debug, Clone, Deserialize)]
struct AnthropicUsageResponse {
    #[serde(default)]
    input_tokens: usize,
    #[serde(default)]
    output_tokens: usize,
    #[serde(default)]
    cache_creation_input_tokens: Option<usize>,
    #[serde(default)]
    cache_read_input_tokens: Option<usize>,
}

pub type AnthropicClient = ApiClient;

pub fn build_chat_completions_url(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") || trimmed.ends_with("/openai") {
        format!("{}/chat/completions", trimmed)
    } else {
        format!("{}/v1/chat/completions", trimmed)
    }
}

pub(crate) fn build_anthropic_messages_url(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/messages") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") {
        format!("{}/messages", trimmed)
    } else {
        format!("{}/v1/messages", trimmed)
    }
}

pub(crate) fn build_anthropic_count_tokens_url(base_url: &str) -> String {
    format!(
        "{}/count_tokens",
        build_anthropic_messages_url(base_url).trim_end_matches('/')
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_anthropic_messages_request(
    model: &str,
    messages: Vec<ChatMessage>,
    tools: Option<Vec<ToolDefinition>>,
    max_tokens: usize,
    temperature: f32,
    stream: bool,
    cache_enabled: bool,
    prompt_cache_metadata: Option<&PromptCacheMetadata>,
) -> GatewayResult<AnthropicMessagesRequest> {
    let auto_cache = cache_enabled
        && prompt_cache_metadata
            .map(|metadata| metadata.top_level_auto_cache)
            .unwrap_or(true);
    let (system, messages) = split_anthropic_prompt(messages, prompt_cache_metadata, auto_cache)?;
    Ok(AnthropicMessagesRequest {
        model: model.to_string(),
        max_tokens,
        messages,
        system,
        stream,
        temperature,
        tools: convert_anthropic_tools(
            tools,
            cache_enabled
                && prompt_cache_metadata
                    .map(|metadata| metadata.explicit_tool_cache_breakpoint)
                    .unwrap_or(false),
        ),
    })
}

pub(crate) fn build_anthropic_count_tokens_request(
    model: &str,
    messages: Vec<ChatMessage>,
    tools: Option<Vec<ToolDefinition>>,
    cache_enabled: bool,
    prompt_cache_metadata: Option<&PromptCacheMetadata>,
) -> GatewayResult<AnthropicCountTokensRequest> {
    let auto_cache = cache_enabled
        && prompt_cache_metadata
            .map(|metadata| metadata.top_level_auto_cache)
            .unwrap_or(true);
    let (system, messages) = split_anthropic_prompt(messages, prompt_cache_metadata, auto_cache)?;
    Ok(AnthropicCountTokensRequest {
        model: model.to_string(),
        messages,
        system,
        tools: convert_anthropic_tools(
            tools,
            cache_enabled
                && prompt_cache_metadata
                    .map(|metadata| metadata.explicit_tool_cache_breakpoint)
                    .unwrap_or(false),
        ),
    })
}

fn split_anthropic_prompt(
    messages: Vec<ChatMessage>,
    prompt_cache_metadata: Option<&PromptCacheMetadata>,
    auto_cache: bool,
) -> GatewayResult<(Option<Vec<AnthropicSystemBlock>>, Vec<AnthropicMessage>)> {
    let mut system_blocks = Vec::new();
    let mut anthropic_messages = Vec::new();

    if let Some(metadata) = prompt_cache_metadata {
        system_blocks = metadata
            .system_blocks
            .iter()
            .enumerate()
            .map(|(index, block)| AnthropicSystemBlock {
                kind: "text".to_string(),
                text: block.text.clone(),
                cache_control: system_block_cache_breakpoint(metadata, index),
            })
            .collect::<Vec<_>>();
        if !metadata.prepended_user_context_blocks.is_empty() {
            let content = metadata
                .prepended_user_context_blocks
                .iter()
                .enumerate()
                .map(|(index, block)| AnthropicContentBlock::Text {
                    text: block.text.clone(),
                    cache_control: should_mark_org_cache_block(metadata, index)
                        .then(anthropic_cache_breakpoint),
                })
                .collect::<Vec<_>>();
            anthropic_messages.push(AnthropicMessage {
                role: "user".to_string(),
                content,
            });
        }
    }

    for message in messages {
        match message.role.as_str() {
            "system" => {
                if prompt_cache_metadata.is_some() {
                    continue;
                }
                let text = message.content.unwrap_or_default().trim().to_string();
                if !text.is_empty() {
                    system_blocks.push(AnthropicSystemBlock {
                        kind: "text".to_string(),
                        text,
                        cache_control: None,
                    });
                }
            }
            "user" => {
                let text = message.content.unwrap_or_default();
                if !text.trim().is_empty() {
                    push_anthropic_message(
                        &mut anthropic_messages,
                        "user",
                        AnthropicContentBlock::Text {
                            text,
                            cache_control: None,
                        },
                    );
                }
            }
            "assistant" => {
                if let Some(reasoning) = message.reasoning_content {
                    if !reasoning.trim().is_empty() {
                        push_anthropic_message(
                            &mut anthropic_messages,
                            "assistant",
                            AnthropicContentBlock::Text {
                                text: format!("[thinking]\n{}", reasoning),
                                cache_control: None,
                            },
                        );
                    }
                }

                if let Some(content) = message.content {
                    if !content.trim().is_empty() {
                        push_anthropic_message(
                            &mut anthropic_messages,
                            "assistant",
                            AnthropicContentBlock::Text {
                                text: content,
                                cache_control: None,
                            },
                        );
                    }
                }

                if let Some(tool_calls) = message.tool_calls {
                    for tool_call in tool_calls {
                        let input = parse_tool_arguments_value(&tool_call.function.arguments);
                        push_anthropic_message(
                            &mut anthropic_messages,
                            "assistant",
                            AnthropicContentBlock::ToolUse {
                                id: tool_call.id,
                                name: tool_call.function.name,
                                input,
                                cache_control: None,
                            },
                        );
                    }
                }
            }
            "tool" => {
                let tool_use_id = message.tool_call_id.unwrap_or_default();
                let content = message.content.unwrap_or_default();
                if tool_use_id.trim().is_empty() {
                    if !content.trim().is_empty() {
                        push_anthropic_message(
                            &mut anthropic_messages,
                            "user",
                            AnthropicContentBlock::Text {
                                text: content,
                                cache_control: None,
                            },
                        );
                    }
                } else {
                    push_anthropic_message(
                        &mut anthropic_messages,
                        "user",
                        AnthropicContentBlock::ToolResult {
                            tool_use_id,
                            content,
                            cache_control: None,
                        },
                    );
                }
            }
            _ => {
                if let Some(content) = message.content {
                    if !content.trim().is_empty() {
                        push_anthropic_message(
                            &mut anthropic_messages,
                            "user",
                            AnthropicContentBlock::Text {
                                text: content,
                                cache_control: None,
                            },
                        );
                    }
                }
            }
        }
    }

    if auto_cache {
        apply_auto_cache_breakpoint(&mut system_blocks, &mut anthropic_messages);
    }

    Ok((
        (!system_blocks.is_empty()).then_some(system_blocks),
        anthropic_messages,
    ))
}

fn push_anthropic_message(
    messages: &mut Vec<AnthropicMessage>,
    role: &str,
    block: AnthropicContentBlock,
) {
    if let Some(last_message) = messages.last_mut() {
        if last_message.role == role {
            last_message.content.push(block);
            return;
        }
    }

    messages.push(AnthropicMessage {
        role: role.to_string(),
        content: vec![block],
    });
}

fn convert_anthropic_tools(
    tools: Option<Vec<ToolDefinition>>,
    explicit_cache_breakpoint: bool,
) -> Option<Vec<AnthropicToolDefinition>> {
    tools.map(|tools| {
        let last_index = tools.len().saturating_sub(1);
        tools
            .into_iter()
            .enumerate()
            .map(|(index, tool)| AnthropicToolDefinition {
                name: tool.function.name,
                description: tool.function.description,
                input_schema: tool.function.parameters,
                cache_control: (explicit_cache_breakpoint && index == last_index)
                    .then(anthropic_cache_breakpoint),
            })
            .collect()
    })
}

pub(crate) fn cache_enabled() -> bool {
    !std::env::var("DISABLE_PROMPT_CACHE")
        .map(|value| matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn anthropic_cache_breakpoint() -> AnthropicCacheControl {
    AnthropicCacheControl {
        kind: "ephemeral".to_string(),
    }
}

fn apply_auto_cache_breakpoint(
    system_blocks: &mut [AnthropicSystemBlock],
    messages: &mut [AnthropicMessage],
) {
    if let Some(last_message) = messages.last_mut() {
        if let Some(last_block) = last_message.content.last_mut() {
            mark_content_block_cache_breakpoint(last_block);
            return;
        }
    }

    if let Some(last_system_block) = system_blocks.last_mut() {
        last_system_block.cache_control = Some(anthropic_cache_breakpoint());
    }
}

fn mark_content_block_cache_breakpoint(block: &mut AnthropicContentBlock) {
    match block {
        AnthropicContentBlock::Text { cache_control, .. }
        | AnthropicContentBlock::ToolUse { cache_control, .. }
        | AnthropicContentBlock::ToolResult { cache_control, .. } => {
            *cache_control = Some(anthropic_cache_breakpoint());
        }
    }
}

fn should_mark_global_cache_block(blocks: &[ApiPromptCacheTextBlock], index: usize) -> bool {
    blocks
        .iter()
        .rposition(|block| block.cache_scope == ApiPromptCacheScope::Global)
        == Some(index)
}

fn should_mark_org_system_cache_block(metadata: &PromptCacheMetadata, index: usize) -> bool {
    metadata.prepended_user_context_blocks.is_empty()
        && metadata
            .system_blocks
            .iter()
            .rposition(|block| block.cache_scope == ApiPromptCacheScope::Org)
            == Some(index)
}

fn should_mark_org_cache_block(metadata: &PromptCacheMetadata, index: usize) -> bool {
    metadata
        .prepended_user_context_blocks
        .iter()
        .rposition(|block| block.cache_scope == ApiPromptCacheScope::Org)
        == Some(index)
}

fn system_block_cache_breakpoint(
    metadata: &PromptCacheMetadata,
    index: usize,
) -> Option<AnthropicCacheControl> {
    if should_mark_global_cache_block(&metadata.system_blocks, index)
        || should_mark_org_system_cache_block(metadata, index)
    {
        Some(anthropic_cache_breakpoint())
    } else {
        None
    }
}

fn parse_tool_arguments_value(arguments: &str) -> Value {
    serde_json::from_str(arguments).unwrap_or_else(|_| json!({ "raw": arguments }))
}

pub(crate) fn anthropic_response_to_chat_response(
    response: AnthropicMessageResponse,
) -> ChatResponse {
    let mut answer_chunks = Vec::new();
    let mut reasoning_chunks = Vec::new();
    let mut tool_calls = Vec::new();

    for block in response.content {
        let block_type = block
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match block_type {
            "text" => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    answer_chunks.push(text.to_string());
                }
            }
            "thinking" => {
                if let Some(thinking) = block.get("thinking").and_then(Value::as_str) {
                    reasoning_chunks.push(thinking.to_string());
                }
            }
            "tool_use" => {
                let id = block
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let input = block.get("input").cloned().unwrap_or(Value::Null);
                tool_calls.push(ToolCall {
                    id,
                    r#type: "function".to_string(),
                    function: ToolCallFunction {
                        name,
                        arguments: serde_json::to_string(&input)
                            .unwrap_or_else(|_| "{}".to_string()),
                    },
                });
            }
            _ => {}
        }
    }

    let usage = response.usage.map(|usage| {
        let prompt_tokens = usage.input_tokens
            + usage.cache_creation_input_tokens.unwrap_or_default()
            + usage.cache_read_input_tokens.unwrap_or_default();
        let completion_tokens = usage.output_tokens;
        Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
        }
    });

    ChatResponse {
        id: response.id,
        object: "chat.completion".to_string(),
        created: chrono::Utc::now().timestamp(),
        model: response.model,
        choices: vec![Choice {
            index: 0,
            message: ChatMessage {
                role: "assistant".to_string(),
                content: (!answer_chunks.is_empty()).then(|| answer_chunks.join("")),
                reasoning_content: (!reasoning_chunks.is_empty())
                    .then(|| reasoning_chunks.join("")),
                tool_calls: (!tool_calls.is_empty()).then_some(tool_calls),
                tool_call_id: None,
            },
            finish_reason: response.stop_reason,
        }],
        usage,
    }
}

pub(crate) fn should_retry_with_large_output(response: &ChatResponse) -> bool {
    response.choices.iter().any(|choice| {
        matches!(
            choice.finish_reason.as_deref(),
            Some("length" | "max_tokens" | "max_output_tokens")
        )
    })
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
