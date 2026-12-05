//! Worldgen ABI re-exported from `rai-plugin-api`.
//!
//! The shared crate is the single source of truth for the engine↔plugin
//! contract. `ABI_VERSION` changes require rebuilding both host and plugin.

pub use rai_plugin_api::worldgen::*;

/// Error returned by helpers that cross the FFI boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct AbiError {
    /// Status code.
    pub status: Status,
    /// Human-readable message (empty when there is no detail).
    pub message: String,
}

impl AbiError {
    /// Error without a message.
    #[must_use]
    pub const fn new(status: Status) -> Self {
        Self {
            status,
            message: String::new(),
        }
    }
}

impl std::fmt::Display for AbiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.message.is_empty() {
            write!(formatter, "worldgen FFI: {:?}", self.status)
        } else {
            write!(
                formatter,
                "worldgen FFI {:?}: {}",
                self.status, self.message
            )
        }
    }
}

impl std::error::Error for AbiError {}
