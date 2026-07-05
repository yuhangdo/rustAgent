use agent_protocol::{ContextError, Message, MessageRole, ModelProfile};
use serde::{Deserialize, Serialize};

use crate::{estimate_message_tokens, estimate_text_tokens, PromptSection};

const RECENT_MESSAGES_AFTER_SESSION_COMPACT: usize = 6;
const TOOL_RESULT_EXCERPT_CHARS: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionLevel {
    None,
    Micro,
    Session,
    Full,
}

#[derive(Debug, Clone)]
pub struct ContextRequest {
    pub profile: ModelProfile,
    pub sections: Vec<PromptSection>,
    pub messages: Vec<Message>,
    pub reserved_output_tokens: usize,
    pub tool_schema_tokens: usize,
}

impl ContextRequest {
    pub fn new(profile: ModelProfile) -> Self {
        Self {
            reserved_output_tokens: profile.max_output_tokens,
            profile,
            sections: Vec::new(),
            messages: Vec::new(),
            tool_schema_tokens: 0,
        }
    }

    pub fn with_section(mut self, section: PromptSection) -> Self {
        self.sections.push(section);
        self
    }

    pub fn with_message(mut self, message: Message) -> Self {
        self.messages.push(message);
        self
    }

    pub fn with_tool_schema_tokens(mut self, tokens: usize) -> Self {
        self.tool_schema_tokens = tokens;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedContext {
    pub system: String,
    pub messages: Vec<Message>,
    pub estimated_input_tokens: usize,
    pub max_output_tokens: usize,
    pub compaction: CompactionLevel,
    pub dropped_messages: usize,
    pub dropped_sections: Vec<String>,
}

pub trait ContextEngine: Send + Sync {
    fn prepare(&self, request: ContextRequest) -> Result<PreparedContext, ContextError>;
}

#[derive(Debug, Clone, Default)]
pub struct DefaultContextEngine;

impl ContextEngine for DefaultContextEngine {
    fn prepare(&self, request: ContextRequest) -> Result<PreparedContext, ContextError> {
        let budget = request
            .profile
            .context_window
            .checked_sub(request.reserved_output_tokens)
            .and_then(|remaining| remaining.checked_sub(request.tool_schema_tokens))
            .ok_or_else(context_blocked)?;
        let max_output_tokens = request.reserved_output_tokens;
        let mut sections = request.sections;
        sort_sections(&mut sections);
        let mut messages = request.messages;
        let mut system = render_sections(&sections);

        if let Some(tokens) = fits(&system, &messages, budget) {
            return Ok(prepared(
                max_output_tokens,
                system,
                messages,
                tokens,
                CompactionLevel::None,
                0,
                Vec::new(),
            ));
        }

        let micro_changed = compact_tool_results(&mut messages);
        if micro_changed {
            if let Some(tokens) = fits(&system, &messages, budget) {
                return Ok(prepared(
                    max_output_tokens,
                    system,
                    messages,
                    tokens,
                    CompactionLevel::Micro,
                    0,
                    Vec::new(),
                ));
            }
        }

        let original_message_count = messages.len();
        if messages.len() > RECENT_MESSAGES_AFTER_SESSION_COMPACT {
            messages.drain(..messages.len() - RECENT_MESSAGES_AFTER_SESSION_COMPACT);
        }
        let dropped_messages = original_message_count - messages.len();
        if dropped_messages > 0 {
            if let Some(tokens) = fits(&system, &messages, budget) {
                return Ok(prepared(
                    max_output_tokens,
                    system,
                    messages,
                    tokens,
                    CompactionLevel::Session,
                    dropped_messages,
                    Vec::new(),
                ));
            }
        }

        let mut dropped_sections = Vec::new();
        let mut index = sections.len();
        while index > 0 {
            index -= 1;
            if !sections[index].required {
                dropped_sections.push(sections.remove(index).id);
                system = render_sections(&sections);
                if let Some(tokens) = fits(&system, &messages, budget) {
                    return Ok(prepared(
                        max_output_tokens,
                        system,
                        messages,
                        tokens,
                        CompactionLevel::Full,
                        dropped_messages,
                        dropped_sections,
                    ));
                }
            }
        }

        while messages.len() > 1 {
            messages.remove(0);
            if let Some(tokens) = fits(&system, &messages, budget) {
                return Ok(prepared(
                    max_output_tokens,
                    system,
                    messages,
                    tokens,
                    CompactionLevel::Full,
                    original_message_count - 1,
                    dropped_sections,
                ));
            }
        }

        Err(context_blocked())
    }
}

fn prepared(
    max_output_tokens: usize,
    system: String,
    messages: Vec<Message>,
    estimated_input_tokens: usize,
    compaction: CompactionLevel,
    dropped_messages: usize,
    dropped_sections: Vec<String>,
) -> PreparedContext {
    PreparedContext {
        system,
        messages,
        estimated_input_tokens,
        max_output_tokens,
        compaction,
        dropped_messages,
        dropped_sections,
    }
}

fn sort_sections(sections: &mut [PromptSection]) {
    sections.sort_by(|left, right| {
        right
            .priority
            .cmp(&left.priority)
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn render_sections(sections: &[PromptSection]) -> String {
    sections
        .iter()
        .filter(|section| !section.content.trim().is_empty())
        .map(|section| section.content.trim())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn fits(system: &str, messages: &[Message], budget: usize) -> Option<usize> {
    let tokens =
        estimate_text_tokens(system) + messages.iter().map(estimate_message_tokens).sum::<usize>();
    (tokens <= budget).then_some(tokens)
}

fn compact_tool_results(messages: &mut [Message]) -> bool {
    let mut changed = false;
    for message in messages {
        if message.role == MessageRole::Tool
            && message.content.chars().count() > TOOL_RESULT_EXCERPT_CHARS
        {
            let head = message
                .content
                .chars()
                .take(TOOL_RESULT_EXCERPT_CHARS / 2)
                .collect::<String>();
            let tail = message
                .content
                .chars()
                .rev()
                .take(TOOL_RESULT_EXCERPT_CHARS / 2)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>();
            message.content = format!("{head}\n[compacted tool result]\n{tail}");
            changed = true;
        }
    }
    changed
}

fn context_blocked() -> ContextError {
    ContextError::new(
        "context_blocked",
        "required context and latest message exceed the model context window",
    )
}
