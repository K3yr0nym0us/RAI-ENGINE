use std::path::Path;

/// Magic header of the `.raisave` container. Distinct from the manifest
/// document magic in [`crate::save_format`] (`RAISAVE\0`).
pub const CONTAINER_MAGIC: &[u8; 4] = b"RAIS";
/// Current container format version.
pub const CONTAINER_FORMAT_VERSION: u16 = 1;
/// Fixed header size, as in the `.raiasset` format.
pub const CONTAINER_HEADER_SIZE: usize = 128;
/// Fixed directory-entry size.
pub const CONTAINER_ENTRY_SIZE: usize = 64;
/// Alignment of every entry-data chunk.
pub const CONTAINER_ALIGNMENT: u64 = 8;

/// Entry name of the manifest document inside the container. The manifest
/// keeps its own `RAISAVE\0` framing ([`crate::save_format`]); the container
/// treats it as an opaque entry.
pub const MANIFEST_ENTRY: &str = "manifest.json";

/// What an entry is. Drives the per-entry compression policy on write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EntryKind {
    /// The `manifest.json` document (already `RAISAVE`-framed).
    Manifest = 0,
    /// A generic project asset (audio, fonts, images, sprites...).
    Asset = 1,
    /// An i18n catalog under `i18n/`.
    Catalog = 2,
    /// A Rhai script extracted under `scripting/`.
    Script = 3,
    /// A baked `.raiasset` model; stored uncompressed (already compressed).
    Model = 4,
}

impl EntryKind {
    pub(super) fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Manifest),
            1 => Some(Self::Asset),
            2 => Some(Self::Catalog),
            3 => Some(Self::Script),
            4 => Some(Self::Model),
            _ => None,
        }
    }

    /// Whether this kind tries LZ4 on write. Models are baked assets whose
    /// chunks are already compressed, so LZ4 on top would only cost CPU.
    pub(super) fn tries_lz4(self) -> bool {
        self != Self::Model
    }
}

/// Compression codec recorded per directory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EntryCodec {
    /// Bytes are stored as-is.
    Store = 0,
    /// LZ4 block with the original size prepended (`lz4_flex`), as in `.raiasset`.
    Lz4 = 1,
}

impl EntryCodec {
    pub(super) fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Store),
            1 => Some(Self::Lz4),
            _ => None,
        }
    }
}

/// Source bytes of one entry to write. `File` is read one entry at a time,
/// so writing a project never holds the whole container in memory.
pub enum EntrySource<'a> {
    Bytes(&'a [u8]),
    File(&'a Path),
}

/// One entry handed to [`write_container`](super::write_container).
pub struct EntryInput<'a> {
    pub name: &'a str,
    pub kind: EntryKind,
    pub source: EntrySource<'a>,
}

impl<'a> EntryInput<'a> {
    pub fn bytes(name: &'a str, kind: EntryKind, data: &'a [u8]) -> Self {
        Self {
            name,
            kind,
            source: EntrySource::Bytes(data),
        }
    }

    pub fn file(name: &'a str, kind: EntryKind, path: &'a Path) -> Self {
        Self {
            name,
            kind,
            source: EntrySource::File(path),
        }
    }
}

/// Summary of a successful write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContainerWriteReport {
    pub entries: usize,
    /// Sum of the raw (uncompressed) entry sizes.
    pub raw_bytes: u64,
    /// Sum of the stored entry sizes.
    pub stored_bytes: u64,
}

/// Parsed container header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainerHeader {
    pub version: u16,
    pub entry_count: u64,
    pub directory_offset: u64,
    pub names_offset: u64,
    pub names_len: u64,
    pub data_offset: u64,
}

/// One directory entry, as read back from the container index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryInfo {
    pub name: String,
    pub kind: EntryKind,
    pub codec: EntryCodec,
    pub offset: u64,
    pub stored_size: u64,
    pub raw_size: u64,
}

pub(super) fn align_up(value: u64, alignment: u64) -> u64 {
    value.div_ceil(alignment) * alignment
}

/// Windows device names cannot be written as plain files; `extract_to`
/// materializes entries on disk, so reject them in any path component.
const WINDOWS_DEVICE_NAMES: [&str; 24] = [
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4", "COM5",
    "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
    "LPT9",
];

/// Validates and normalizes an entry name: forward slashes, project-relative,
/// no empty/`..`/`.` components, no drive prefix or leading slash, no NUL,
/// no `:` (drive prefix / NTFS alternate data streams) and no Windows device
/// names, since extraction writes these paths to disk.
pub(super) fn normalize_entry_name(name: &str) -> Result<String, String> {
    let normalized = name.replace('\\', "/");
    let invalid = || format!("nombre de entrada inválido en el contenedor: '{name}'");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.contains('\0')
        || normalized.contains(':')
    {
        return Err(invalid());
    }
    for part in normalized.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(invalid());
        }
        let stem = part.split('.').next().unwrap_or(part);
        if WINDOWS_DEVICE_NAMES
            .iter()
            .any(|device| stem.eq_ignore_ascii_case(device))
        {
            return Err(invalid());
        }
    }
    Ok(normalized)
}

/// Whether `bytes` start with the container magic. Used by the editor to
/// distinguish a `.raisave` container from a legacy ZIP `.save` without
/// reading the whole file.
pub fn has_container_magic(bytes: &[u8]) -> bool {
    bytes.len() >= CONTAINER_MAGIC.len() && &bytes[..CONTAINER_MAGIC.len()] == CONTAINER_MAGIC
}
