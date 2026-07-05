//! Model provider adapters implementing the protocol gateway port.

mod client;
mod streaming;

pub use client::*;
pub use streaming::{StreamSnapshot, StreamToolCall, StreamUpdate, StreamingAssembler};
