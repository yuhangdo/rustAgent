use super::*;
use agent_protocol::{provider_kind_for_base_url, ProviderKind};

#[test]
fn provider_kind_detects_anthropic_and_fallback_urls() {
    assert_eq!(
        provider_kind_for_base_url("https://api.anthropic.com"),
        ProviderKind::AnthropicNative
    );
    assert_eq!(
        provider_kind_for_base_url("https://api.openai.com/v1"),
        ProviderKind::OpenAICompatible
    );
    assert_eq!(
        provider_kind_for_base_url("https://openrouter.ai/api/v1"),
        ProviderKind::OpenRouterCompatible
    );
    assert_eq!(
        provider_kind_for_base_url("https://generativelanguage.googleapis.com"),
        ProviderKind::GeminiCompatible
    );
}

#[test]
fn openai_chat_request_serializes_reasoning_effort() {
    let request = ChatRequest {
        model: "openrouter/owl-alpha".to_string(),
        messages: vec![ChatMessage::user("hello")],
        max_tokens: 128,
        stream: true,
        temperature: 0.7,
        tools: None,
        reasoning: Some(ChatReasoningOptions::new("high")),
    };

    let serialized = serde_json::to_value(&request).expect("serialize request");
    assert_eq!(serialized["reasoning"]["effort"], "high");
    assert_eq!(serialized["reasoning"]["exclude"], false);
}

#[test]
fn anthropic_count_tokens_request_serializes_system_messages_and_cache_control() {
    let request = build_anthropic_count_tokens_request(
        "claude-sonnet-4-20250514",
        vec![
            ChatMessage::system("system"),
            ChatMessage::user("hello"),
            ChatMessage::assistant_with_tools(vec![ToolCall {
                id: "call_1".to_string(),
                r#type: "function".to_string(),
                function: ToolCallFunction {
                    name: "search".to_string(),
                    arguments: r#"{"path":"src"}"#.to_string(),
                },
            }]),
        ],
        Some(vec![ToolDefinition::new(
            "search",
            "Find text",
            json!({"type":"object","properties":{"path":{"type":"string"}}}),
        )]),
        true,
        None,
    )
    .expect("count tokens request");

    let serialized = serde_json::to_value(&request).expect("serialized request");
    assert_eq!(
        serialized["system"][0]["text"],
        Value::String("system".to_string())
    );
    assert_eq!(serialized["messages"][0]["role"], "user");
    assert_eq!(serialized["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(serialized["tools"][0]["name"], "search");
    assert_eq!(
        serialized["messages"][1]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
}

#[test]
fn anthropic_request_applies_explicit_cache_breakpoints_from_metadata() {
    let metadata = PromptCacheMetadata {
        system_blocks: vec![
            ApiPromptCacheTextBlock {
                text: "global rules".to_string(),
                cache_scope: ApiPromptCacheScope::Global,
            },
            ApiPromptCacheTextBlock {
                text: "dynamic runtime".to_string(),
                cache_scope: ApiPromptCacheScope::None,
            },
        ],
        prepended_user_context_blocks: vec![ApiPromptCacheTextBlock {
            text: "project memory".to_string(),
            cache_scope: ApiPromptCacheScope::Org,
        }],
        explicit_tool_cache_breakpoint: true,
        top_level_auto_cache: true,
    };

    let request = build_anthropic_messages_request(
        "claude-sonnet-4-20250514",
        vec![ChatMessage::user("latest question")],
        Some(vec![ToolDefinition::new(
            "search",
            "Find text",
            json!({"type":"object","properties":{"path":{"type":"string"}}}),
        )]),
        1024,
        0.0,
        false,
        true,
        Some(&metadata),
    )
    .expect("anthropic request");

    let serialized = serde_json::to_value(&request).expect("serialized request");
    assert_eq!(serialized["tools"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(
        serialized["system"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert_eq!(serialized["messages"][0]["role"], "user");
    assert_eq!(
        serialized["messages"][0]["content"][0]["text"],
        "project memory"
    );
    assert_eq!(
        serialized["messages"][0]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert_eq!(
        serialized["messages"][0]["content"][1]["text"],
        "latest question"
    );
    assert_eq!(
        serialized["messages"][0]["content"][1]["cache_control"]["type"],
        "ephemeral"
    );
}

#[test]
fn anthropic_response_parses_text_reasoning_tool_use_and_usage() {
    let response = AnthropicMessageResponse {
        id: "msg_1".to_string(),
        model: "claude-sonnet-4-20250514".to_string(),
        content: vec![
            json!({"type":"thinking","thinking":"Need more context. "}),
            json!({"type":"text","text":"Here is the answer. "}),
            json!({"type":"tool_use","id":"toolu_1","name":"search","input":{"path":"src","pattern":"auth"}}),
        ],
        stop_reason: Some("tool_use".to_string()),
        usage: Some(AnthropicUsageResponse {
            input_tokens: 200,
            output_tokens: 35,
            cache_creation_input_tokens: Some(12),
            cache_read_input_tokens: Some(8),
        }),
    };

    let parsed = anthropic_response_to_chat_response(response);
    let choice = &parsed.choices[0];

    assert_eq!(
        choice.message.content.as_deref(),
        Some("Here is the answer. ")
    );
    assert_eq!(
        choice.message.reasoning_content.as_deref(),
        Some("Need more context. ")
    );
    assert_eq!(choice.message.tool_calls.as_ref().map(Vec::len), Some(1));
    assert_eq!(parsed.usage.unwrap().total_tokens, 255);
}

#[test]
fn slot_retry_only_triggers_on_length_finish_reasons() {
    let length_response = ChatResponse {
        id: "resp_1".to_string(),
        object: "chat.completion".to_string(),
        created: 0,
        model: "claude-sonnet-4".to_string(),
        choices: vec![Choice {
            index: 0,
            message: ChatMessage::assistant("partial"),
            finish_reason: Some("length".to_string()),
        }],
        usage: None,
    };
    let stop_response = ChatResponse {
        choices: vec![Choice {
            finish_reason: Some("stop".to_string()),
            ..length_response.choices[0].clone()
        }],
        ..length_response.clone()
    };

    assert!(should_retry_with_large_output(&length_response));
    assert!(!should_retry_with_large_output(&stop_response));
}
