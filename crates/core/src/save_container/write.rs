use std::collections::HashSet;
use std::fs;
use std::io::Write;

use super::types::{
    CONTAINER_ALIGNMENT, CONTAINER_ENTRY_SIZE, CONTAINER_FORMAT_VERSION, CONTAINER_HEADER_SIZE,
    CONTAINER_MAGIC, ContainerWriteReport, EntryCodec, EntryInput, EntryKind, EntrySource,
    align_up, normalize_entry_name,
};

struct PreparedEntry {
    name: String,
    kind: EntryKind,
    codec: EntryCodec,
    body: Vec<u8>,
    raw_size: u64,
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
