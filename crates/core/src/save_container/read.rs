use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::types::{
    CONTAINER_ENTRY_SIZE, CONTAINER_FORMAT_VERSION, CONTAINER_HEADER_SIZE, CONTAINER_MAGIC,
    ContainerHeader, EntryCodec, EntryInfo, EntryKind, normalize_entry_name,
};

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
