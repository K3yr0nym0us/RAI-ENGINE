//! Merged entities (real boolean union of figures) and the viewport clipboard.

pub mod config;
pub mod cut;
pub mod data;
mod menu;
pub mod ops;
pub mod sources;
pub mod spawn;
pub mod union;

pub use data::{MERGED_MARKER, MergedMesh, SharedMergedMesh};
pub(crate) use ops::MergeJob;

#[cfg(test)]
mod cut_tests;
#[cfg(test)]
mod tests;
