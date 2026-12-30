//! Merged entities (real boolean union of figures) and the viewport clipboard.

pub mod backup;
pub mod config;
pub mod data;
mod menu;
pub mod ops;
pub mod sources;
pub mod spawn;
pub mod union;

pub use data::{MERGED_MARKER, MergedMesh, SharedMergedMesh};

#[cfg(test)]
mod tests;
