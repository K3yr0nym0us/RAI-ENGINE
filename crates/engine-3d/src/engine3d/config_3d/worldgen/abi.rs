//! Worldgen ABI re-exported from `rer-plugin-api`.
//!
//! The shared crate is the single source of truth for the engine↔plugin
//! contract; the engine no longer keeps a duplicate copy.

pub use rer_plugin_api::worldgen::*;
