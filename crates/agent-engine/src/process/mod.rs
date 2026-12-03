//! Shared command construction and bounded process execution for CLI engines.

pub mod builder;
pub mod redact_stream;
pub mod runner;
pub mod stream;

pub use builder::*;
pub use redact_stream::{install_process_secrets, redact_stream_text, scope_output_secrets};
pub use runner::*;
pub use stream::*;

#[cfg(all(test, unix))]
mod tests;
