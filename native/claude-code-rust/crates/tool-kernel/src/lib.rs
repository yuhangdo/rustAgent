//! Provider-independent tool contracts, validation, authorization ports, and execution.

mod contracts;
mod executor;
mod registry;
mod schema;
mod workspace;

pub use contracts::*;
pub use executor::*;
pub use registry::{ToolRegistry, ToolRegistryError};
pub use schema::{validate_json_input, ToolInputValidationError};
pub use workspace::WorkspaceGrant;
