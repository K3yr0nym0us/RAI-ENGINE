//! Worldgen ABI re-exported from `rai-plugin-api`.
//!
//! The shared crate is the single source of truth for the engine↔plugin
//! contract; the engine no longer keeps a duplicate copy.

pub use rai_plugin_api::worldgen::*;
