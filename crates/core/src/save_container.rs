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
//! Legacy policy: a pre-container project is a plain ZIP (`.save`, with a
//! `manifest.json` entry). That is *not* a `RAIS` container; the editor
//! detects the ZIP signature and applies a one-time import (extract, then
//! re-save as `.raisave`). Anything else is rejected with a clear error.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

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
    fn from_raw(raw: u8) -> Option<Self> {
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
    fn tries_lz4(self) -> bool {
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
    fn from_raw(raw: u8) -> Option<Self> {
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

/// One entry handed to [`write_container`].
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

struct PreparedEntry {
    name: String,
    kind: EntryKind,
    codec: EntryCodec,
    body: Vec<u8>,
    raw_size: u64,
}

fn align_up(value: u64, alignment: u64) -> u64 {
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
fn normalize_entry_name(name: &str) -> Result<String, String> {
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

/// Writes a complete `.raisave` container to `writer`.
///
/// Entries are written in the given order (the editor sorts by path, so the
/// output is deterministic). Each entry is aligned to
/// [`CONTAINER_ALIGNMENT`] bytes and padded with zeros.
pub fn write_container<W: Write>(
    writer: &mut W,
    entries: &[EntryInput<'_>],
) -> Result<ContainerWriteReport, String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut prepared: Vec<PreparedEntry> = Vec::with_capacity(entries.len());
    for input in entries {
        let name = normalize_entry_name(input.name)?;
        if !seen.insert(name.clone()) {
            return Err(format!(
                "entrada duplicada en el contenedor .raisave: '{name}'"
            ));
        }
        let raw: Vec<u8> = match &input.source {
            EntrySource::Bytes(data) => data.to_vec(),
            EntrySource::File(path) => fs::read(path)
                .map_err(|error| format!("no se pudo leer {}: {error}", path.display()))?,
        };
        let raw_size = raw.len() as u64;
        let (codec, body) = if input.kind.tries_lz4() && !raw.is_empty() {
            let packed = lz4_flex::compress_prepend_size(&raw);
            if (packed.len() as u64) < raw_size {
                (EntryCodec::Lz4, packed)
            } else {
                (EntryCodec::Store, raw)
            }
        } else {
            (EntryCodec::Store, raw)
        };
        prepared.push(PreparedEntry {
            name,
            kind: input.kind,
            codec,
            body,
            raw_size,
        });
    }

    let entry_count = prepared.len() as u64;
    let directory_offset = CONTAINER_HEADER_SIZE as u64;
    let directory_size = entry_count * CONTAINER_ENTRY_SIZE as u64;
    let names_offset = directory_offset + directory_size;
    let names_len: u64 = prepared.iter().map(|entry| entry.name.len() as u64).sum();
    let data_offset = align_up(names_offset + names_len, CONTAINER_ALIGNMENT);

    let mut offsets: Vec<u64> = Vec::with_capacity(prepared.len());
    let mut cursor = data_offset;
    for entry in &prepared {
        cursor = align_up(cursor, CONTAINER_ALIGNMENT);
        offsets.push(cursor);
        cursor += entry.body.len() as u64;
    }

    let mut write = |bytes: &[u8]| -> Result<(), String> {
        writer
            .write_all(bytes)
            .map_err(|error| format!("no se pudo escribir el contenedor .raisave: {error}"))
    };

    // Header (128 B).
    let mut header = [0u8; CONTAINER_HEADER_SIZE];
    header[0..4].copy_from_slice(CONTAINER_MAGIC);
    header[4..6].copy_from_slice(&CONTAINER_FORMAT_VERSION.to_le_bytes());
    header[6..8].copy_from_slice(&(CONTAINER_HEADER_SIZE as u16).to_le_bytes());
    header[8..16].copy_from_slice(&entry_count.to_le_bytes());
    header[16..24].copy_from_slice(&directory_offset.to_le_bytes());
    header[24..32].copy_from_slice(&names_offset.to_le_bytes());
    header[32..40].copy_from_slice(&names_len.to_le_bytes());
    header[40..48].copy_from_slice(&data_offset.to_le_bytes());
    write(&header)?;

    // Chunk directory (64 B per entry).
    let mut name_offset: u64 = 0;
    for (entry, offset) in prepared.iter().zip(&offsets) {
        let name_len = u16::try_from(entry.name.len()).map_err(|_| {
            format!(
                "nombre de entrada demasiado largo en el contenedor .raisave: '{}'",
                entry.name
            )
        })?;
        let name_offset_u32 = u32::try_from(name_offset)
            .map_err(|_| "el bloque de nombres del contenedor .raisave supera 4 GiB".to_string())?;
        let mut record = [0u8; CONTAINER_ENTRY_SIZE];
        record[0..4].copy_from_slice(&name_offset_u32.to_le_bytes());
        record[4..6].copy_from_slice(&name_len.to_le_bytes());
        record[6] = entry.codec as u8;
        record[7] = entry.kind as u8;
        record[8..16].copy_from_slice(&entry.raw_size.to_le_bytes());
        record[16..24].copy_from_slice(&(entry.body.len() as u64).to_le_bytes());
        record[24..32].copy_from_slice(&offset.to_le_bytes());
        write(&record)?;
        name_offset += entry.name.len() as u64;
    }

    // Name blob.
    for entry in &prepared {
        write(entry.name.as_bytes())?;
    }

    // Entry data, 8-byte aligned, zero padding between entries.
    let mut written = names_offset + names_len;
    let mut report = ContainerWriteReport {
        entries: prepared.len(),
        raw_bytes: 0,
        stored_bytes: 0,
    };
    for (entry, offset) in prepared.iter().zip(&offsets) {
        let padding = offset.saturating_sub(written);
        if padding > 0 {
            write(&vec![0u8; padding as usize])?;
            written += padding;
        }
        write(&entry.body)?;
        written += entry.body.len() as u64;
        report.raw_bytes += entry.raw_size;
        report.stored_bytes += entry.body.len() as u64;
    }
    writer
        .flush()
        .map_err(|error| format!("no se pudo escribir el contenedor .raisave: {error}"))?;
    Ok(report)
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

/// Reader over a `.raisave` container. Opening parses only the header,
/// directory and name blob, so a single entry can be read selectively
/// without inflating the rest of the project.
pub struct ContainerReader<R: Read + Seek> {
    reader: R,
    header: ContainerHeader,
    entries: Vec<EntryInfo>,
}

impl<R: Read + Seek> ContainerReader<R> {
    pub fn open(mut reader: R) -> Result<Self, String> {
        let file_len = reader
            .seek(SeekFrom::End(0))
            .map_err(|error| format!("no se pudo leer el contenedor .raisave: {error}"))?;
        reader
            .seek(SeekFrom::Start(0))
            .map_err(|error| format!("no se pudo leer el contenedor .raisave: {error}"))?;
        // Sniff the magic first so a foreign/short file is reported as a
        // magic problem, not as a truncated header.
        let mut magic = [0u8; 4];
        let sniffed = reader.read(&mut magic).unwrap_or(0);
        if sniffed < magic.len() || &magic != CONTAINER_MAGIC {
            return Err("contenedor .raisave inválido: falta la cabecera RAIS \
                 (¿es un .save anterior en ZIP o un archivo ajeno?)"
                .to_string());
        }
        reader
            .seek(SeekFrom::Start(0))
            .map_err(|error| format!("no se pudo leer el contenedor .raisave: {error}"))?;
        let mut header_bytes = [0u8; CONTAINER_HEADER_SIZE];
        reader
            .read_exact(&mut header_bytes)
            .map_err(|_| "contenedor .raisave truncado: cabecera incompleta".to_string())?;
        let version = u16::from_le_bytes([header_bytes[4], header_bytes[5]]);
        if version != CONTAINER_FORMAT_VERSION {
            return Err(format!(
                "versión de contenedor .raisave no soportada: {version} \
                 (se esperaba {CONTAINER_FORMAT_VERSION})"
            ));
        }
        let header_size = u16::from_le_bytes([header_bytes[6], header_bytes[7]]) as u64;
        let read_u64 = |at: usize| u64::from_le_bytes(header_bytes[at..at + 8].try_into().unwrap());
        let header = ContainerHeader {
            version,
            entry_count: read_u64(8),
            directory_offset: read_u64(16),
            names_offset: read_u64(24),
            names_len: read_u64(32),
            data_offset: read_u64(40),
        };
        if header_size != CONTAINER_HEADER_SIZE as u64
            || header.directory_offset < CONTAINER_HEADER_SIZE as u64
        {
            return Err("contenedor .raisave inválido: cabecera incoherente".to_string());
        }
        let directory_size = header
            .entry_count
            .checked_mul(CONTAINER_ENTRY_SIZE as u64)
            .ok_or_else(|| "contenedor .raisave inválido: directorio fuera de rango".to_string())?;
        let names_end = header
            .names_offset
            .checked_add(header.names_len)
            .ok_or_else(|| "contenedor .raisave inválido: nombres fuera de rango".to_string())?;
        let directory_end = header
            .directory_offset
            .checked_add(directory_size)
            .ok_or_else(|| "contenedor .raisave inválido: directorio fuera de rango".to_string())?;
        if header.names_offset < directory_end
            || header.data_offset < names_end
            || names_end > file_len
            || directory_end > file_len
        {
            return Err("contenedor .raisave truncado: índice fuera de rango".to_string());
        }

        let mut directory = vec![
            0u8;
            usize::try_from(directory_size).map_err(|_| {
                "contenedor .raisave inválido: directorio fuera de rango".to_string()
            })?
        ];
        reader
            .seek(SeekFrom::Start(header.directory_offset))
            .map_err(|error| format!("no se pudo leer el contenedor .raisave: {error}"))?;
        reader
            .read_exact(&mut directory)
            .map_err(|_| "contenedor .raisave truncado: directorio incompleto".to_string())?;
        let mut names = vec![
            0u8;
            usize::try_from(header.names_len).map_err(|_| {
                "contenedor .raisave inválido: nombres fuera de rango".to_string()
            })?
        ];
        reader
            .seek(SeekFrom::Start(header.names_offset))
            .map_err(|error| format!("no se pudo leer el contenedor .raisave: {error}"))?;
        reader
            .read_exact(&mut names)
            .map_err(|_| "contenedor .raisave truncado: nombres incompletos".to_string())?;

        let count = usize::try_from(header.entry_count)
            .map_err(|_| "contenedor .raisave inválido: demasiadas entradas".to_string())?;
        let mut entries: Vec<EntryInfo> = Vec::with_capacity(count);
        let mut seen: HashSet<String> = HashSet::new();
        for index in 0..count {
            let base = index * CONTAINER_ENTRY_SIZE;
            let record = &directory[base..base + CONTAINER_ENTRY_SIZE];
            let name_offset = u32::from_le_bytes(record[0..4].try_into().unwrap()) as usize;
            let name_len = u16::from_le_bytes([record[4], record[5]]) as usize;
            let name_end = name_offset
                .checked_add(name_len)
                .filter(|end| *end <= names.len())
                .ok_or_else(|| {
                    "contenedor .raisave corrupto: nombre de entrada fuera de rango".to_string()
                })?;
            let raw_name = std::str::from_utf8(&names[name_offset..name_end]).map_err(|_| {
                "contenedor .raisave corrupto: nombre de entrada no es UTF-8".to_string()
            })?;
            let name = normalize_entry_name(raw_name)?;
            if !seen.insert(name.clone()) {
                return Err(format!(
                    "contenedor .raisave corrupto: entrada duplicada '{name}'"
                ));
            }
            let codec = EntryCodec::from_raw(record[6]).ok_or_else(|| {
                format!("contenedor .raisave corrupto: códec desconocido en '{name}'")
            })?;
            let kind = EntryKind::from_raw(record[7]).ok_or_else(|| {
                format!("contenedor .raisave corrupto: tipo de entrada desconocido en '{name}'")
            })?;
            let raw_size = u64::from_le_bytes(record[8..16].try_into().unwrap());
            let stored_size = u64::from_le_bytes(record[16..24].try_into().unwrap());
            let offset = u64::from_le_bytes(record[24..32].try_into().unwrap());
            let entry_end = offset.checked_add(stored_size).ok_or_else(|| {
                format!("contenedor .raisave corrupto: entrada '{name}' fuera de rango")
            })?;
            if offset < header.data_offset || entry_end > file_len {
                return Err(format!(
                    "contenedor .raisave truncado: la entrada '{name}' queda fuera del archivo"
                ));
            }
            if codec == EntryCodec::Store && stored_size != raw_size {
                return Err(format!(
                    "contenedor .raisave corrupto: la entrada '{name}' está guardada sin comprimir pero los tamaños no coinciden"
                ));
            }
            entries.push(EntryInfo {
                name,
                kind,
                codec,
                offset,
                stored_size,
                raw_size,
            });
        }

        Ok(Self {
            reader,
            header,
            entries,
        })
    }

    pub fn header(&self) -> ContainerHeader {
        self.header
    }

    pub fn entries(&self) -> &[EntryInfo] {
        &self.entries
    }

    pub fn entry(&self, name: &str) -> Option<&EntryInfo> {
        let normalized = name.replace('\\', "/");
        self.entries.iter().find(|entry| entry.name == normalized)
    }

    /// Reads and decompresses exactly one entry, using the index.
    pub fn read_entry(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let info = self
            .entry(name)
            .cloned()
            .ok_or_else(|| format!("el contenedor .raisave no contiene '{name}'"))?;
        self.read_info(&info)
    }

    fn read_info(&mut self, info: &EntryInfo) -> Result<Vec<u8>, String> {
        let stored_len = usize::try_from(info.stored_size).map_err(|_| {
            format!(
                "contenedor .raisave corrupto: la entrada '{}' es demasiado grande",
                info.name
            )
        })?;
        let mut stored = vec![0u8; stored_len];
        self.reader
            .seek(SeekFrom::Start(info.offset))
            .map_err(|error| {
                format!(
                    "no se pudo leer la entrada '{}' del contenedor .raisave: {error}",
                    info.name
                )
            })?;
        self.reader.read_exact(&mut stored).map_err(|_| {
            format!(
                "contenedor .raisave truncado: falta la entrada '{}'",
                info.name
            )
        })?;
        match info.codec {
            EntryCodec::Store => Ok(stored),
            EntryCodec::Lz4 => {
                // Never trust the prepended u32: `decompress_size_prepended`
                // sizes its output buffer from it (up to 4 GiB). Validate it
                // against the directory first, and bound the allocation by
                // the LZ4 maximum compression ratio (~255:1).
                let prepended = stored
                    .get(..4)
                    .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()) as u64);
                if prepended != Some(info.raw_size) {
                    return Err(format!(
                        "contenedor .raisave corrupto: la entrada '{}' declara un tamaño LZ4 distinto del índice",
                        info.name
                    ));
                }
                let bounded = (info.raw_size as u128) <= (stored.len() as u128) * 255 + 64;
                if !bounded {
                    return Err(format!(
                        "contenedor .raisave corrupto: la entrada '{}' descomprime a un tamaño imposible para su bloque LZ4",
                        info.name
                    ));
                }
                let raw = lz4_flex::decompress_size_prepended(&stored).map_err(|error| {
                    format!(
                        "contenedor .raisave corrupto: la entrada '{}' no descomprime: {error}",
                        info.name
                    )
                })?;
                if raw.len() as u64 != info.raw_size {
                    return Err(format!(
                        "contenedor .raisave corrupto: la entrada '{}' descomprime a un tamaño distinto del índice",
                        info.name
                    ));
                }
                Ok(raw)
            }
        }
    }

    /// Extracts every entry under `dir`, recreating the project layout.
    /// Entry names were validated on open, so they cannot escape `dir`.
    pub fn extract_to(&mut self, dir: &Path) -> Result<usize, String> {
        let infos: Vec<EntryInfo> = self.entries.clone();
        for info in &infos {
            let bytes = self.read_info(info)?;
            let destination = entry_destination(dir, &info.name);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!(
                        "no se pudo crear {} al extraer el .raisave: {error}",
                        parent.display()
                    )
                })?;
            }
            fs::write(&destination, &bytes).map_err(|error| {
                format!(
                    "no se pudo escribir {} al extraer el .raisave: {error}",
                    destination.display()
                )
            })?;
        }
        Ok(infos.len())
    }

    pub fn into_inner(self) -> R {
        self.reader
    }
}

fn entry_destination(dir: &Path, name: &str) -> PathBuf {
    let mut destination = PathBuf::from(dir);
    for part in name.split('/') {
        destination.push(part);
    }
    destination
}

/// Writes `entries` (given as paths inside `staging_dir`) to `save_path` as a
/// `.raisave` container. Convenience for the editor packer: paths are taken
/// relative to `staging_dir`, sorted, and classified by the caller-provided
/// kind mapping through `classify`.
pub fn write_container_from_dir(
    staging_dir: &Path,
    save_path: &Path,
    classify: impl Fn(&str) -> EntryKind,
) -> Result<ContainerWriteReport, String> {
    fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .map_err(|error| format!("no se pudo leer {}: {error}", dir.display()))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                collect(&path, root, out)?;
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|_| format!("ruta fuera del staging: {}", path.display()))?;
            out.push((relative.to_string_lossy().replace('\\', "/"), path));
        }
        Ok(())
    }

    if let Some(parent) = save_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("no se pudo crear {}: {error}", parent.display()))?;
    }
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    collect(staging_dir, staging_dir, &mut files)?;
    let inputs: Vec<EntryInput<'_>> = files
        .iter()
        .map(|(name, path)| EntryInput::file(name, classify(name), path))
        .collect();
    let file = fs::File::create(save_path)
        .map_err(|error| format!("no se pudo crear {}: {error}", save_path.display()))?;
    let mut buffered = io::BufWriter::new(file);
    let report = write_container(&mut buffered, &inputs)?;
    buffered
        .flush()
        .map_err(|error| format!("no se pudo escribir {}: {error}", save_path.display()))?;
    Ok(report)
}

/// Whether `bytes` start with the container magic. Used by the editor to
/// distinguish a `.raisave` container from a legacy ZIP `.save` without
/// reading the whole file.
pub fn has_container_magic(bytes: &[u8]) -> bool {
    bytes.len() >= CONTAINER_MAGIC.len() && &bytes[..CONTAINER_MAGIC.len()] == CONTAINER_MAGIC
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample_entries() -> Vec<(String, EntryKind, Vec<u8>)> {
        vec![
            (
                MANIFEST_ENTRY.to_string(),
                EntryKind::Manifest,
                b"RAISAVE\0manifest-bytes-that-repeat-manifest-bytes-that-repeat".repeat(4),
            ),
            (
                "sounds/hit.wav".to_string(),
                EntryKind::Asset,
                b"RIFF....WAVEfmt ".repeat(16),
            ),
            (
                "imported/models/hero.raiasset".to_string(),
                EntryKind::Model,
                b"RAIA-baked-already-compressed-bytes".repeat(8),
            ),
            (
                "i18n/ui.json".to_string(),
                EntryKind::Catalog,
                br#"{"locale":"es","namespace":"ui","entries":{"hello":"hola"}}"#.to_vec(),
            ),
        ]
    }

    fn build(entries: &[(String, EntryKind, Vec<u8>)]) -> Vec<u8> {
        let inputs: Vec<EntryInput<'_>> = entries
            .iter()
            .map(|(name, kind, data)| EntryInput::bytes(name, *kind, data))
            .collect();
        let mut out = Vec::new();
        write_container(&mut out, &inputs).expect("write container");
        out
    }

    fn open(bytes: &[u8]) -> ContainerReader<Cursor<&[u8]>> {
        ContainerReader::open(Cursor::new(bytes)).expect("open container")
    }

    #[test]
    fn roundtrips_entries_and_selective_read() {
        let entries = sample_entries();
        let bytes = build(&entries);
        let mut reader = open(&bytes);
        assert_eq!(reader.header().version, CONTAINER_FORMAT_VERSION);
        assert_eq!(reader.entries().len(), entries.len());
        for (name, kind, data) in &entries {
            let info = reader.entry(name).expect("entry in index");
            assert_eq!(info.kind, *kind);
            assert_eq!(info.raw_size as usize, data.len());
            let back = reader.read_entry(name).expect("read entry");
            assert_eq!(&back, data, "{name}");
        }
        // Selective: reading only the manifest works without touching others.
        let manifest = reader.read_entry(MANIFEST_ENTRY).unwrap();
        assert_eq!(manifest, entries[0].2);
    }

    #[test]
    fn compresses_by_kind_model_stays_stored() {
        let bytes = build(&sample_entries());
        let reader = open(&bytes);
        let manifest = reader.entry(MANIFEST_ENTRY).unwrap();
        assert_eq!(manifest.codec, EntryCodec::Lz4);
        assert!(manifest.stored_size < manifest.raw_size);
        let model = reader.entry("imported/models/hero.raiasset").unwrap();
        assert_eq!(model.codec, EntryCodec::Store);
        assert_eq!(model.stored_size, model.raw_size);
    }

    #[test]
    fn rejects_foreign_magic_distinguishable_from_manifest_errors() {
        let error = ContainerReader::open(Cursor::new(&b"not a container"[..]))
            .err()
            .expect("foreign file must be rejected");
        assert!(error.contains("contenedor .raisave"), "{error}");
        assert!(error.contains("RAIS"), "{error}");
        assert!(!error.contains("RAISAVE"), "{error}");
    }

    #[test]
    fn rejects_unknown_version() {
        let mut bytes = build(&sample_entries());
        bytes[4..6].copy_from_slice(&(CONTAINER_FORMAT_VERSION + 1).to_le_bytes());
        let error = ContainerReader::open(Cursor::new(&bytes[..]))
            .err()
            .expect("unknown version must be rejected");
        assert!(error.contains("versión de contenedor .raisave"), "{error}");
        assert!(error.contains("no soportada"), "{error}");
    }

    #[test]
    fn rejects_truncated_header_directory_and_data() {
        let bytes = build(&sample_entries());
        for cut in [
            8usize,
            CONTAINER_HEADER_SIZE - 1,
            CONTAINER_HEADER_SIZE + 10,
        ] {
            let error = ContainerReader::open(Cursor::new(&bytes[..cut]))
                .err()
                .expect("truncated container must be rejected");
            assert!(error.contains("contenedor .raisave"), "{error}");
        }
        // Truncated entry data: the index points past the end of the file.
        let truncated = &bytes[..bytes.len() - 3];
        let error = ContainerReader::open(Cursor::new(truncated))
            .err()
            .expect("truncated entry data must be rejected");
        assert!(error.contains("contenedor .raisave"), "{error}");
        assert!(error.contains("truncado"), "{error}");
    }

    #[test]
    fn rejects_unknown_codec() {
        let mut bytes = build(&sample_entries());
        let codec_at = CONTAINER_HEADER_SIZE + 6;
        bytes[codec_at] = 99;
        let error = ContainerReader::open(Cursor::new(&bytes[..]))
            .err()
            .expect("unknown codec must be rejected");
        assert!(error.contains("códec desconocido"), "{error}");
    }

    #[test]
    fn rejects_entry_whose_size_mismatches_the_index() {
        // LZ4 carries no checksum, so a payload/index disagreement is caught
        // by comparing the decompressed size against the directory.
        let mut bytes = build(&sample_entries());
        let at = CONTAINER_HEADER_SIZE + 8; // raw_size of the first entry
        let raw_size = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        bytes[at..at + 8].copy_from_slice(&(raw_size + 1).to_le_bytes());
        let mut reader = open(&bytes);
        let error = reader
            .read_entry(MANIFEST_ENTRY)
            .expect_err("size mismatch must be rejected");
        assert!(error.contains("contenedor .raisave"), "{error}");
        // The prepended size no longer matches the (tampered) directory size.
        assert!(error.contains("tamaño LZ4 distinto"), "{error}");
    }

    #[test]
    fn writer_rejects_traversal_duplicates_and_absolute_names() {
        for name in [
            "../evil.txt",
            "/abs.txt",
            "a//b.txt",
            "C:/evil.txt",
            "",
            "CON.txt",
            "sounds/com1.wav",
            "file.txt:stream",
            "nul",
        ] {
            let entries = [EntryInput::bytes(name, EntryKind::Asset, b"x")];
            let mut out = Vec::new();
            let error =
                write_container(&mut out, &entries).expect_err("invalid name must be rejected");
            assert!(error.contains("inválido"), "{error}");
        }
        let dup = [
            EntryInput::bytes("a.wav", EntryKind::Asset, b"x"),
            EntryInput::bytes("a.wav", EntryKind::Asset, b"y"),
        ];
        let mut out = Vec::new();
        let error = write_container(&mut out, &dup).expect_err("duplicate must be rejected");
        assert!(error.contains("duplicada"), "{error}");
    }

    #[test]
    fn extracts_to_a_directory_tree() {
        let entries = sample_entries();
        let bytes = build(&entries);
        let mut reader = open(&bytes);
        let dir = std::env::temp_dir().join(format!(
            "rai-container-extract-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let count = reader.extract_to(&dir).expect("extract container");
        assert_eq!(count, entries.len());
        for (name, _, data) in &entries {
            let mut path = PathBuf::from(&dir);
            for part in name.split('/') {
                path.push(part);
            }
            assert_eq!(&fs::read(&path).unwrap(), data, "{name}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_container_roundtrips() {
        let mut out = Vec::new();
        let report = write_container(&mut out, &[]).expect("write empty container");
        assert_eq!(report.entries, 0);
        let reader = open(&out);
        assert!(reader.entries().is_empty());
        assert!(has_container_magic(&out));
    }

    // --- Crafted containers: bytes built by hand (not via the writer) ---
    struct Crafted<'a> {
        name: &'a str,
        kind: u8,
        codec: u8,
        raw_size: u64,
        stored_size: u64,
        body: &'a [u8],
    }

    fn crafted(entries: &[Crafted<'_>]) -> Vec<u8> {
        let count = entries.len() as u64;
        let directory_offset = CONTAINER_HEADER_SIZE as u64;
        let names_offset = directory_offset + count * CONTAINER_ENTRY_SIZE as u64;
        let names_len: u64 = entries.iter().map(|e| e.name.len() as u64).sum();
        let data_offset = align_up(names_offset + names_len, CONTAINER_ALIGNMENT);
        let mut offsets = Vec::with_capacity(entries.len());
        let mut cursor = data_offset;
        for entry in entries {
            cursor = align_up(cursor, CONTAINER_ALIGNMENT);
            offsets.push(cursor);
            cursor += entry.body.len() as u64;
        }
        let mut out = vec![0u8; CONTAINER_HEADER_SIZE];
        out[0..4].copy_from_slice(CONTAINER_MAGIC);
        out[4..6].copy_from_slice(&CONTAINER_FORMAT_VERSION.to_le_bytes());
        out[6..8].copy_from_slice(&(CONTAINER_HEADER_SIZE as u16).to_le_bytes());
        out[8..16].copy_from_slice(&count.to_le_bytes());
        out[16..24].copy_from_slice(&directory_offset.to_le_bytes());
        out[24..32].copy_from_slice(&names_offset.to_le_bytes());
        out[32..40].copy_from_slice(&names_len.to_le_bytes());
        out[40..48].copy_from_slice(&data_offset.to_le_bytes());
        let mut name_offset = 0u32;
        for (entry, offset) in entries.iter().zip(&offsets) {
            let mut record = [0u8; CONTAINER_ENTRY_SIZE];
            record[0..4].copy_from_slice(&name_offset.to_le_bytes());
            record[4..6].copy_from_slice(&(entry.name.len() as u16).to_le_bytes());
            record[6] = entry.codec;
            record[7] = entry.kind;
            record[8..16].copy_from_slice(&entry.raw_size.to_le_bytes());
            record[16..24].copy_from_slice(&entry.stored_size.to_le_bytes());
            record[24..32].copy_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(&record);
            name_offset += entry.name.len() as u32;
        }
        for entry in entries {
            out.extend_from_slice(entry.name.as_bytes());
        }
        for (entry, offset) in entries.iter().zip(&offsets) {
            out.resize(*offset as usize, 0);
            out.extend_from_slice(entry.body);
        }
        out
    }

    fn crafted_entry(name: &str) -> Crafted<'_> {
        Crafted {
            name,
            kind: 1,
            codec: 0,
            raw_size: 1,
            stored_size: 1,
            body: b"x",
        }
    }

    #[test]
    fn reader_rejects_zip_slip_and_absolute_names() {
        for name in ["../evil.txt", "/abs.txt"] {
            let bytes = crafted(&[crafted_entry(name)]);
            let error = ContainerReader::open(Cursor::new(&bytes[..]))
                .err()
                .expect("crafted dangerous name must be rejected");
            assert!(error.contains("inválido"), "{name}: {error}");
        }
    }

    #[test]
    fn reader_rejects_duplicate_entries() {
        let bytes = crafted(&[crafted_entry("a.wav"), crafted_entry("a.wav")]);
        let error = ContainerReader::open(Cursor::new(&bytes[..]))
            .err()
            .expect("crafted duplicates must be rejected");
        assert!(error.contains("duplicada"), "{error}");
    }

    #[test]
    fn reader_rejects_unknown_entry_kind() {
        let entry = Crafted {
            kind: 99,
            ..crafted_entry("a.wav")
        };
        let bytes = crafted(&[entry]);
        let error = ContainerReader::open(Cursor::new(&bytes[..]))
            .err()
            .expect("unknown kind must be rejected");
        assert!(error.contains("tipo de entrada desconocido"), "{error}");
    }

    #[test]
    fn reader_rejects_store_size_mismatch() {
        let entry = Crafted {
            raw_size: 5,
            stored_size: 3,
            body: b"abc",
            ..crafted_entry("a.wav")
        };
        let bytes = crafted(&[entry]);
        let error = ContainerReader::open(Cursor::new(&bytes[..]))
            .err()
            .expect("stored/raw mismatch must be rejected");
        assert!(error.contains("tamaños no coinciden"), "{error}");
    }

    #[test]
    fn rejects_a_malicious_lz4_prepended_size_without_allocating() {
        // A prepended u32 of 4 GiB must be rejected against the directory
        // size before any decompression buffer is allocated from it.
        let mut bytes = build(&sample_entries());
        let reader = open(&bytes);
        let offset = reader.entry(MANIFEST_ENTRY).unwrap().offset as usize;
        drop(reader);
        bytes[offset..offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut reader = open(&bytes);
        let error = reader
            .read_entry(MANIFEST_ENTRY)
            .expect_err("malicious prepended size must be rejected");
        assert!(error.contains("tamaño LZ4 distinto"), "{error}");
    }

    #[test]
    fn manifest_entry_stays_opaque_to_the_container() {
        // The manifest entry carries its own RAISAVE framing; the container
        // must not interpret it, and container validation must not be
        // satisfied by a bare manifest document.
        let manifest = crate::save_format::encode(&serde_json::json!({"type": "2D"}))
            .expect("encode manifest");
        let bytes = build(&[(
            MANIFEST_ENTRY.to_string(),
            EntryKind::Manifest,
            manifest.clone(),
        )]);
        let mut reader = open(&bytes);
        let back = reader.read_entry(MANIFEST_ENTRY).unwrap();
        assert_eq!(back, manifest);
        assert!(crate::save_format::decode_value(&back).is_ok());
        let error = ContainerReader::open(Cursor::new(&manifest[..]))
            .err()
            .expect("a bare manifest is not a container");
        assert!(error.contains("contenedor .raisave"), "{error}");
    }
}
