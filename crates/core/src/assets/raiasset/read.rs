use std::collections::HashMap;

use bytemuck::Pod;

use crate::assets::mesh::{SkinnedMeshVertex, StaticMeshVertex};
use crate::assets::rtex::{RtexData, read_rtex};
use crate::assets::vertex_codec::{PackedSkinnedVertex, PackedStaticVertex};

use super::codec::read_pod_vec;
use super::types::{
    ASSET_HEADER_SIZE, AssetFlags, AssetHeader, CHUNK_ENTRY_SIZE, ChunkEntry, ChunkType,
    LZ4_SIZE_PREFIX_BYTES, MAX_DECOMPRESSED_CHUNK_BYTES, MAX_DECOMPRESSED_TOTAL_BYTES,
    PACKED_VERTEX_FLAG, RAIA_MAGIC, SourceExt,
};

#[derive(Clone, Debug)]
pub struct RaiassetFile {
    pub header: AssetHeader,
    pub chunks: Vec<ChunkEntry>,
    pub raw_bytes: Vec<u8>,
    /// Cuerpos descomprimidos por LZ4, indexados por `ChunkEntry::offset`.
    decompressed: HashMap<u64, Vec<u8>>,
}

/// Computes the cumulative decompressed total after adding `chunk_bytes`, enforcing a hard budget.
/// Returns `None` on overflow or when the budget would be exceeded.
pub(super) fn checked_decompressed_total(
    used: u64,
    chunk_bytes: usize,
    budget: u64,
) -> Option<u64> {
    let next = used.checked_add(u64::try_from(chunk_bytes).ok()?)?;
    (next <= budget).then_some(next)
}

pub fn read_raiasset(bytes: Vec<u8>) -> std::io::Result<RaiassetFile> {
    if bytes.len() < ASSET_HEADER_SIZE {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "archivo demasiado corto",
        ));
    }
    if &bytes[0..4] != RAIA_MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "magic RAIA inválido",
        ));
    }
    let importer_version = u16::from_le_bytes([bytes[6], bytes[7]]);
    let flags = AssetFlags::from_bits_truncate(u32::from_le_bytes([
        bytes[8], bytes[9], bytes[10], bytes[11],
    ]));
    let category = bytes[12];
    let source_ext = match bytes[13] {
        0 => SourceExt::Glb,
        1 => SourceExt::Gltf,
        2 => SourceExt::Fbx,
        3 => SourceExt::Unknown,
        other => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("source_ext desconocido: {other}"),
            ));
        }
    };
    let chunk_count = u16::from_le_bytes([bytes[16], bytes[17]]) as usize;
    let material_count = u16::from_le_bytes([bytes[18], bytes[19]]);
    let clip_count = u16::from_le_bytes([bytes[20], bytes[21]]);
    let source_size = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
    let source_mtime_secs = u64::from_le_bytes(bytes[32..40].try_into().unwrap());
    let mut source_sha256 = [0u8; 32];
    source_sha256.copy_from_slice(&bytes[40..72]);

    let header = AssetHeader {
        importer_version,
        flags,
        category,
        source_ext,
        bake_tier: u16::from_le_bytes([bytes[14], bytes[15]]),
        chunk_count: chunk_count as u16,
        material_count,
        clip_count,
        source_size,
        source_mtime_secs,
        source_sha256,
    };

    let dir_start = ASSET_HEADER_SIZE;
    let dir_end = chunk_count
        .checked_mul(CHUNK_ENTRY_SIZE)
        .and_then(|size| dir_start.checked_add(size))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "tabla de chunks fuera de rango",
            )
        })?;
    if bytes.len() < dir_end {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "tabla de chunks truncada",
        ));
    }

    let mut chunks = Vec::with_capacity(chunk_count);
    for i in 0..chunk_count {
        let base = dir_start + i * CHUNK_ENTRY_SIZE;
        let ctype_raw = u32::from_le_bytes(bytes[base..base + 4].try_into().unwrap());
        let chunk_type = match ctype_raw & !PACKED_VERTEX_FLAG {
            1 => ChunkType::Texture,
            2 => ChunkType::Material,
            3 => ChunkType::MeshPartMeta,
            4 => ChunkType::MeshEditorVert,
            5 => ChunkType::MeshEditorIdx,
            6 => ChunkType::MeshPlayVert,
            7 => ChunkType::MeshPlayIdx,
            8 => ChunkType::MeshSkinnedVert,
            9 => ChunkType::MeshSkinnedIdx,
            10 => ChunkType::Skeleton,
            11 => ChunkType::AnimClip,
            12 => ChunkType::MeshEditorLod1Vert,
            13 => ChunkType::MeshEditorLod1Idx,
            14 => ChunkType::MeshEditorLod2Vert,
            15 => ChunkType::MeshEditorLod2Idx,
            16 => ChunkType::MeshPlayLod1Vert,
            17 => ChunkType::MeshPlayLod1Idx,
            18 => ChunkType::MeshPlayLod2Vert,
            19 => ChunkType::MeshPlayLod2Idx,
            other => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("chunk_type desconocido: {other}"),
                ));
            }
        };
        let packed_vertices = ctype_raw & PACKED_VERTEX_FLAG != 0;
        if packed_vertices && !chunk_type.holds_vertices() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("chunk_type desconocido: {ctype_raw}"),
            ));
        }
        let chunk_index = u32::from_le_bytes(bytes[base + 4..base + 8].try_into().unwrap());
        let compressed = bytes[base + 8] != 0;
        let offset = u64::from_le_bytes(bytes[base + 16..base + 24].try_into().unwrap());
        let size = u64::from_le_bytes(bytes[base + 24..base + 32].try_into().unwrap());
        chunks.push(ChunkEntry {
            chunk_type,
            chunk_index,
            compressed,
            packed_vertices,
            offset,
            size,
        });
    }

    // Descomprime una sola vez los chunks comprimidos: el resto de la API sigue
    // viendo `&[u8]` con el cuerpo en claro.
    let mut decompressed: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut total_decompressed: u64 = 0;
    for entry in &chunks {
        if !entry.compressed {
            continue;
        }
        if decompressed.contains_key(&entry.offset) {
            continue;
        }
        let start = usize::try_from(entry.offset).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })?;
        let size = usize::try_from(entry.size).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })?;
        let end = start.checked_add(size).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })?;
        let packed = bytes.get(start..end).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })?;
        // Never trust the prepended u32: `decompress_size_prepended` would
        // allocate it verbatim (up to 4 GiB). Validate it against the strict
        // cap and the LZ4 maximum compression ratio (~255:1) first, then
        // decompress into a buffer sized by the validated value.
        let expected = packed
            .get(..LZ4_SIZE_PREFIX_BYTES)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
            .and_then(|size| usize::try_from(size).ok())
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk LZ4 sin tamaño")
            })?;
        if expected == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "chunk LZ4 con tamaño cero",
            ));
        }
        if expected > MAX_DECOMPRESSED_CHUNK_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "chunk LZ4 de {expected} bytes supera el tope de {MAX_DECOMPRESSED_CHUNK_BYTES}"
                ),
            ));
        }
        let payload = &packed[LZ4_SIZE_PREFIX_BYTES..];
        let max_expansion = (payload.len() as u128) * 255 + 64;
        if expected as u128 > max_expansion {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "chunk LZ4 declara un tamaño imposible para su bloque",
            ));
        }
        total_decompressed = checked_decompressed_total(
            total_decompressed,
            expected,
            MAX_DECOMPRESSED_TOTAL_BYTES,
        )
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "total descomprimido LZ4 supera el tope de {MAX_DECOMPRESSED_TOTAL_BYTES} bytes"
                ),
            )
        })?;
        let mut raw = vec![0u8; expected];
        let written = lz4_flex::decompress_into(payload, &mut raw).map_err(|error| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("chunk LZ4 corrupto: {error}"),
            )
        })?;
        if written != expected {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "chunk LZ4 descomprime a un tamaño distinto del declarado",
            ));
        }
        decompressed.insert(entry.offset, raw);
    }

    Ok(RaiassetFile {
        header,
        chunks,
        raw_bytes: bytes,
        decompressed,
    })
}

impl RaiassetFile {
    pub fn chunk_data(&self, entry: &ChunkEntry) -> std::io::Result<&[u8]> {
        if entry.compressed {
            return self
                .decompressed
                .get(&entry.offset)
                .map(Vec::as_slice)
                .ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk comprimido ausente")
                });
        }
        let start = usize::try_from(entry.offset).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })?;
        let size = usize::try_from(entry.size).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })?;
        let end = start.checked_add(size).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })?;
        self.raw_bytes.get(start..end).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "chunk fuera de rango")
        })
    }

    pub fn read_texture(&self, entry: &ChunkEntry) -> std::io::Result<RtexData> {
        let data = self.chunk_data(entry)?;
        read_rtex(&mut std::io::Cursor::new(data))
    }

    pub fn read_editor_vertices(
        &self,
        entry: &ChunkEntry,
    ) -> std::io::Result<Vec<StaticMeshVertex>> {
        self.read_vertices::<StaticMeshVertex, PackedStaticVertex>(entry)
    }

    pub fn read_skinned_vertices(
        &self,
        entry: &ChunkEntry,
    ) -> std::io::Result<Vec<SkinnedMeshVertex>> {
        self.read_vertices::<SkinnedMeshVertex, PackedSkinnedVertex>(entry)
    }

    /// Reads a vertex chunk in either layout (`V` legacy, `P` compact).
    fn read_vertices<V, P>(&self, entry: &ChunkEntry) -> std::io::Result<Vec<V>>
    where
        V: Pod + for<'a> From<&'a P>,
        P: Pod,
    {
        let data = self.chunk_data(entry)?;
        if !entry.packed_vertices {
            return read_pod_vec(data);
        }
        let stride = std::mem::size_of::<P>();
        if !data.len().is_multiple_of(stride) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "tamaño de chunk no alineado",
            ));
        }
        // Expanding must not exceed what a legacy compressed chunk could allocate.
        let fits = (data.len() / stride)
            .checked_mul(std::mem::size_of::<V>())
            .is_some_and(|size| !entry.compressed || size <= MAX_DECOMPRESSED_CHUNK_BYTES);
        if !fits {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "chunk de vértices demasiado grande",
            ));
        }
        Ok(data
            .chunks_exact(stride)
            .map(|bytes| V::from(&bytemuck::pod_read_unaligned::<P>(bytes)))
            .collect())
    }

    pub fn read_indices(&self, entry: &ChunkEntry) -> std::io::Result<Vec<u32>> {
        let data = self.chunk_data(entry)?;
        if !data.len().is_multiple_of(4) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "índices mal alineados",
            ));
        }
        let mut out = vec![0u32; data.len() / 4];
        bytemuck::cast_slice_mut::<u32, u8>(&mut out).copy_from_slice(data);
        Ok(out)
    }

    pub fn chunks_of_type(&self, ty: ChunkType) -> Vec<&ChunkEntry> {
        self.chunks.iter().filter(|c| c.chunk_type == ty).collect()
    }
}
