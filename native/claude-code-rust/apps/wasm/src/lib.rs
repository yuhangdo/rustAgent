//! WASM entry adapter. The implementation remains in the compatibility library during cutover.

#[cfg(target_arch = "wasm32")]
pub use claude_code_rs::wasm::*;
