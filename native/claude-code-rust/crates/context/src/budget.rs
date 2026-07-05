use agent_protocol::Message;

/// Deliberately conservative fallback used when a provider tokenizer is unavailable.
pub fn estimate_text_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

pub fn estimate_message_tokens(message: &Message) -> usize {
    let tool_tokens = message
        .tool_calls
        .iter()
        .map(|call| {
            estimate_text_tokens(&call.name) + estimate_text_tokens(&call.arguments.to_string())
        })
        .sum::<usize>();
    4 + estimate_text_tokens(&message.content)
        + message.reasoning.as_deref().map_or(0, estimate_text_tokens)
        + tool_tokens
}
