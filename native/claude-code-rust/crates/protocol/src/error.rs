use serde::{Deserialize, Serialize};
use thiserror::Error;

macro_rules! domain_error {
    ($name:ident, $label:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
        #[error("{} ({}): {}", $label, .code, .message)]
        pub struct $name {
            pub code: String,
            pub message: String,
        }

        impl $name {
            pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
                Self {
                    code: code.into(),
                    message: message.into(),
                }
            }
        }
    };
}

domain_error!(GatewayError, "gateway error");
domain_error!(ContextError, "context error");
domain_error!(ToolError, "tool error");
domain_error!(StoreError, "store error");
domain_error!(ProtocolError, "protocol error");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "kind", content = "error", rename_all = "snake_case")]
pub enum AgentError {
    #[error(transparent)]
    Gateway(#[from] GatewayError),
    #[error(transparent)]
    Context(#[from] ContextError),
    #[error(transparent)]
    Tool(#[from] ToolError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
}
