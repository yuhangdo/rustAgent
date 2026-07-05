//! MCP stdio/Streamable HTTP transports and remote tool adapters.

mod client;
mod server;
mod transport;

pub use client::{McpClient, RemoteMcpTool};
pub use server::{McpServer, McpServerBackend};
pub use transport::{McpTransport, StdioTransport, StreamableHttpTransport};

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
