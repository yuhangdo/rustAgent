//! Subagent definitions, lifecycle, mailbox, background tasks, and sidechain events.

mod definition;
mod manager;

pub use definition::AgentDefinition;
pub use manager::{LaunchMode, LaunchResult, SubagentEvent, SubagentManager, TaskStatus};
