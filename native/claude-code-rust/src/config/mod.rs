//! Compatibility re-exports for the extracted configuration crate.

pub mod api_config {
    pub use agent_config::api::*;
}

pub mod mcp_config {
    pub use agent_config::mcp::*;
}

pub use agent_config::*;
