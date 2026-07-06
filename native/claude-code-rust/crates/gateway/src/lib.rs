//! Model provider adapters implementing the protocol gateway port.

mod client;
mod error;
mod streaming;
mod wire;

pub use client::*;
pub use error::{GatewayClientError, GatewayResult};
pub use streaming::{StreamSnapshot, StreamToolCall, StreamUpdate, StreamingAssembler};
pub use wire::*;
