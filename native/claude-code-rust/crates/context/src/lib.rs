//! Provider-independent context assembly, token budgeting, memory selection, and compaction.

mod budget;
mod engine;
mod prompt;

pub use budget::{estimate_message_tokens, estimate_text_tokens};
pub use engine::{
    CompactionLevel, ContextEngine, ContextRequest, DefaultContextEngine, PreparedContext,
};
pub use prompt::{PromptSection, PromptSectionSource};
