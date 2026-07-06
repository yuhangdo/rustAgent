//! Built-in tool adapters. All filesystem access is mediated by `WorkspaceGrant`.

mod artifact;
mod command;
mod filesystem;
mod git;
mod memory;
mod stateful;

use std::sync::Arc;

use agent_tool_kernel::{ToolRegistry, ToolRegistryError};

pub use artifact::FilesystemArtifactStore;
pub use command::ExecuteCommandTool;
pub use filesystem::{FileEditTool, FileReadTool, FileWriteTool, ListFilesTool, SearchTool};
pub use git::GitTool;
pub use memory::{
    register_memory_tools, MemoryForgetTool, MemoryGetTool, MemorySearchTool, MemoryWriteTool,
};
pub use stateful::{NoteTool, PlanTool, TaskTool};

pub fn builtin_registry() -> Result<ToolRegistry, ToolRegistryError> {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(FileReadTool))?;
    registry.register(Arc::new(FileWriteTool))?;
    registry.register(Arc::new(FileEditTool))?;
    registry.register(Arc::new(ListFilesTool))?;
    registry.register(Arc::new(SearchTool))?;
    registry.register(Arc::new(ExecuteCommandTool))?;
    registry.register(Arc::new(GitTool))?;
    registry.register(Arc::new(TaskTool))?;
    registry.register(Arc::new(NoteTool))?;
    registry.register(Arc::new(PlanTool))?;
    Ok(registry)
}
