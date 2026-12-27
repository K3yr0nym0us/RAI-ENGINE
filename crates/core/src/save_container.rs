//! Binary project container (`.raisave`), the outer layer of a saved project.
//!
//! This is a *different* layer from the manifest document in
//! [`crate::save_format`]: that module versions the manifest entry itself
//! (magic `RAISAVE\0` + `u16` version + MessagePack). This module versions
//! the container that carries the manifest and every asset file. The two
//! magics and versions are validated independently, and their errors are
//! worded so they cannot be confused (`contenedor .raisave` / `RAIS` here,
//! `manifiesto` / `RAISAVE` there).
//!
//! Layout (all integers little-endian, every chunk 8-byte aligned, mirroring
//! the `.raiasset` bake in `assets::raiasset`):
//!
//! ```text
//! [header: 128 B][chunk directory: N x 64 B][name blob][padding][entry data...]
//! ```
//!
//! Header (128 B):
//! - `0..4`    magic `RAIS`
//! - `4..6`    container format version (`u16`, currently [`CONTAINER_FORMAT_VERSION`])
//! - `6..8`    header size (`u16`, 128)
//! - `8..16`   entry count (`u64`)
//! - `16..24`  directory offset (`u64`, right after the header)
//! - `24..32`  name-blob offset (`u64`)
//! - `32..40`  name-blob length (`u64`)
//! - `40..48`  first entry-data offset (`u64`)
//! - `48..56`  flags (`u64`, reserved, always 0 in v1)
//! - `56..128` reserved (zero)
//!
//! Directory entry (64 B, fixed size so the index is browsable without
//! inflating any entry — selective open):
//! - `0..4`    name offset inside the name blob (`u32`)
//! - `4..6`    name length in bytes (`u16`)
//! - `6`       codec (`0` = stored, `1` = LZ4 with prepended size)
//! - `7`       entry kind ([`EntryKind`])
//! - `8..16`   raw (uncompressed) size (`u64`)
//! - `16..24`  stored size (`u64`)
//! - `24..32`  absolute file offset of the entry data (`u64`)
//! - `32..64`  reserved (zero)
//!
//! Entry names are project-relative paths with forward slashes (for example
//! `manifest.json`, `sounds/hit.wav`, `imported/models/<id>.raiasset`).
//! Absolute paths, `..` components and duplicates are rejected.
//!
//! Codec policy by kind: manifest, catalogs, scripts and generic assets try
//! LZ4 and fall back to stored when compression does not shrink the data;
//! baked models (`.raiasset`, already LZ4/BC compressed) are always stored.
//!
//! Saving replaces the file atomically (temporary in the same folder, flush,
//! read-back check, rename); no backup copies are kept.
//!
//! Legacy policy: a pre-container project is a plain ZIP (`.save`, with a
//! `manifest.json` entry). That is *not* a `RAIS` container; the editor
//! detects the ZIP signature and applies a one-time import (extract, then
//! re-save as `.raisave`). Anything else is rejected with a clear error.

mod atomic;
mod dir;
mod read;
mod types;
mod write;

#[cfg(test)]
mod tests;

pub use dir::write_container_from_dir;
pub use read::ContainerReader;
pub use types::{
    CONTAINER_ALIGNMENT, CONTAINER_ENTRY_SIZE, CONTAINER_FORMAT_VERSION, CONTAINER_HEADER_SIZE,
    CONTAINER_MAGIC, ContainerHeader, ContainerWriteReport, EntryCodec, EntryInfo, EntryInput,
    EntryKind, EntrySource, MANIFEST_ENTRY, has_container_magic,
};
pub use write::write_container;
