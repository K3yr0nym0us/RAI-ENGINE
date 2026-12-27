use std::io::Write;

use bytemuck::{Pod, cast_slice};

use crate::assets::mesh::{SkinnedMeshVertex, StaticMeshVertex};
use crate::assets::rtex::{RtexData, rtex_encoded_len, write_rtex};
use crate::assets::vertex_codec::{PackedSkinnedVertex, PackedStaticVertex};

use super::codec::{write_material_chunk, write_mesh_part_meta};
use super::types::{
    ASSET_HEADER_SIZE, AssetFlags, AssetHeader, BakeInput, CHUNK_ENTRY_SIZE, ChunkEntry, ChunkType,
    RAI_IMPORTER_VERSION, RAIA_MAGIC,
};

pub fn write_raiasset(w: &mut impl Write, input: &BakeInput) -> std::io::Result<()> {
    let mut flags = AssetFlags::empty();
    if input.play_parts.is_some() {
        flags |= AssetFlags::HAS_PLAY_CHARACTER;
    }
    if input.skinned_parts.is_some() {
        flags |= AssetFlags::HAS_SKINNED;
    }
    let mut sha = [0u8; 32];
    if let Some(h) = input.source_sha256 {
        sha = h;
        flags |= AssetFlags::HAS_SHA256;
    }

    let mut chunk_bodies: Vec<(ChunkType, u32, ChunkBody<'_>)> = Vec::new();
    for (ti, tex) in input.textures.iter().enumerate() {
        chunk_bodies.push((ChunkType::Texture, ti as u32, ChunkBody::Texture(tex)));
    }

    for mat in &input.materials {
        let mut body = Vec::new();
        write_material_chunk(&mut body, mat)?;
        chunk_bodies.push((
            ChunkType::Material,
            mat.material_index,
            ChunkBody::Owned(body),
        ));
    }

    for part in &input.editor_parts {
        let mut meta = Vec::new();
        write_mesh_part_meta(
            &mut meta,
            part.part_index,
            0,
            part.material_index,
            part.forward_xz,
            part.local_bounds,
            "",
        )?;
        chunk_bodies.push((
            ChunkType::MeshPartMeta,
            part.part_index as u32,
            ChunkBody::Owned(meta),
        ));
        chunk_bodies.push((
            ChunkType::MeshEditorVert,
            part.part_index as u32,
            ChunkBody::StaticVerts(&part.vertices),
        ));
        chunk_bodies.push((
            ChunkType::MeshEditorIdx,
            part.part_index as u32,
            ChunkBody::Indices(&part.indices),
        ));
        for (level, lod) in part.lods.iter().enumerate() {
            let (Some(lod), Some((vert_type, idx_type))) =
                (lod, ChunkType::lod_chunks(false, level + 1))
            else {
                continue;
            };
            chunk_bodies.push((
                vert_type,
                part.part_index as u32,
                ChunkBody::StaticVerts(&lod.vertices),
            ));
            chunk_bodies.push((
                idx_type,
                part.part_index as u32,
                ChunkBody::Indices(&lod.indices),
            ));
        }
    }

    if let Some(play_parts) = &input.play_parts {
        for part in play_parts {
            let mut meta = Vec::new();
            write_mesh_part_meta(
                &mut meta,
                part.part_index,
                1,
                part.material_index,
                part.forward_xz,
                part.local_bounds,
                "",
            )?;
            chunk_bodies.push((
                ChunkType::MeshPartMeta,
                part.part_index as u32,
                ChunkBody::Owned(meta),
            ));
            chunk_bodies.push((
                ChunkType::MeshPlayVert,
                part.part_index as u32,
                ChunkBody::StaticVerts(&part.vertices),
            ));
            chunk_bodies.push((
                ChunkType::MeshPlayIdx,
                part.part_index as u32,
                ChunkBody::Indices(&part.indices),
            ));
            for (level, lod) in part.lods.iter().enumerate() {
                let (Some(lod), Some((vert_type, idx_type))) =
                    (lod, ChunkType::lod_chunks(true, level + 1))
                else {
                    continue;
                };
                chunk_bodies.push((
                    vert_type,
                    part.part_index as u32,
                    ChunkBody::StaticVerts(&lod.vertices),
                ));
                chunk_bodies.push((
                    idx_type,
                    part.part_index as u32,
                    ChunkBody::Indices(&lod.indices),
                ));
            }
        }
    }

    if let Some(skinned) = &input.skinned_parts {
        for part in skinned {
            let mut meta = Vec::new();
            write_mesh_part_meta(
                &mut meta,
                part.part_index,
                2,
                part.material_index,
                [0.0, 1.0],
                ([0.0; 3], [0.0; 3]),
                &part.name,
            )?;
            chunk_bodies.push((
                ChunkType::MeshPartMeta,
                part.part_index as u32,
                ChunkBody::Owned(meta),
            ));
            chunk_bodies.push((
                ChunkType::MeshSkinnedVert,
                part.part_index as u32,
                ChunkBody::SkinnedVerts(&part.vertices),
            ));
            chunk_bodies.push((
                ChunkType::MeshSkinnedIdx,
                part.part_index as u32,
                ChunkBody::Indices(&part.indices),
            ));
        }
    }

    if let Some(sk) = &input.skeleton {
        chunk_bodies.push((ChunkType::Skeleton, 0, ChunkBody::Slice(&sk.blob)));
    }

    for (ci, clip) in input.clips.iter().enumerate() {
        chunk_bodies.push((ChunkType::AnimClip, ci as u32, ChunkBody::Slice(&clip.blob)));
    }

    let chunk_count = u16::try_from(chunk_bodies.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "demasiados chunks"))?;

    let header = AssetHeader {
        importer_version: RAI_IMPORTER_VERSION,
        flags,
        category: input.category,
        source_ext: input.source_ext,
        bake_tier: input.bake_tier,
        chunk_count,
        material_count: input.materials.len() as u16,
        clip_count: input.clips.len() as u16,
        source_size: input.source_size,
        source_mtime_secs: input.source_mtime_secs,
        source_sha256: sha,
    };

    // Compresión por chunk: malla, esqueleto, clips y metadatos. Las texturas
    // quedan fuera (BC7 ya viene compacto y LZ4 encima cuesta CPU en el bake).
    let mut compressed_flags = vec![false; chunk_bodies.len()];
    for (i, (ctype, _, body)) in chunk_bodies.iter_mut().enumerate() {
        if *ctype == ChunkType::Texture {
            continue;
        }
        let raw = body.to_vec()?;
        let packed = lz4_flex::compress_prepend_size(&raw);
        if packed.len() < raw.len() {
            *body = ChunkBody::Owned(packed);
            compressed_flags[i] = true;
        }
    }

    let directory_offset = ASSET_HEADER_SIZE;
    let data_offset = directory_offset + chunk_bodies.len() * CHUNK_ENTRY_SIZE;

    let mut offset = data_offset as u64;
    let mut directory: Vec<ChunkEntry> = Vec::with_capacity(chunk_bodies.len());
    for (i, (ctype, cindex, body)) in chunk_bodies.iter().enumerate() {
        // Alinea cada chunk a 8 B para poder castear bloques Pod sin copiar.
        // `data_offset` ya es múltiplo de 8 (128 + 24·n).
        offset += ((8 - (offset % 8) as usize) % 8) as u64;
        let size = body.len() as u64;
        directory.push(ChunkEntry {
            chunk_type: *ctype,
            chunk_index: *cindex,
            compressed: compressed_flags[i],
            packed_vertices: ctype.holds_vertices(),
            offset,
            size,
        });
        offset += size;
    }

    w.write_all(RAIA_MAGIC)?;
    w.write_all(&[0u8; 2])?; // reservado (antes asset_version)
    w.write_all(&header.importer_version.to_le_bytes())?;
    w.write_all(&header.flags.bits().to_le_bytes())?;
    w.write_all(&[header.category])?;
    w.write_all(&[header.source_ext as u8])?;
    // Bytes 14..16: lado del tier del bake (antes reservados; 0 = cadena completa).
    w.write_all(&header.bake_tier.to_le_bytes())?;
    w.write_all(&header.chunk_count.to_le_bytes())?;
    w.write_all(&header.material_count.to_le_bytes())?;
    w.write_all(&header.clip_count.to_le_bytes())?;
    w.write_all(&[0u8; 2])?; // align → offset 24
    w.write_all(&header.source_size.to_le_bytes())?;
    w.write_all(&header.source_mtime_secs.to_le_bytes())?;
    w.write_all(&header.source_sha256)?;
    w.write_all(&[0u8; 56])?; // reserved → header 128 bytes

    for entry in &directory {
        w.write_all(&entry.stored_type().to_le_bytes())?;
        w.write_all(&entry.chunk_index.to_le_bytes())?;
        w.write_all(&[u8::from(entry.compressed), 0, 0, 0])?;
        w.write_all(&[0u8; 4])?; // align → offset 16 (entrada de 32 B)
        w.write_all(&entry.offset.to_le_bytes())?;
        w.write_all(&entry.size.to_le_bytes())?;
    }

    // Los cuerpos se escriben directamente desde `BakeInput`: antes se
    // acumulaban en `data_blob` y el bake duplicaba el asset entero en memoria.
    let mut written = data_offset as u64;
    for (entry, (_, _, body)) in directory.iter().zip(&chunk_bodies) {
        let padding = (entry.offset - written) as usize;
        if padding > 0 {
            w.write_all(&[0u8; 8][..padding])?;
            written += padding as u64;
        }
        body.write_to(w)?;
        written += entry.size;
    }
    Ok(())
}

/// Cuerpo pendiente de escribir. Los bloques grandes (texturas, vértices,
/// índices) se escriben desde `BakeInput` sin copiarlos a un buffer intermedio.
enum ChunkBody<'a> {
    Owned(Vec<u8>),
    Slice(&'a [u8]),
    Texture(&'a RtexData),
    StaticVerts(&'a [StaticMeshVertex]),
    SkinnedVerts(&'a [SkinnedMeshVertex]),
    Indices(&'a [u32]),
}

impl ChunkBody<'_> {
    fn len(&self) -> usize {
        match self {
            ChunkBody::Owned(bytes) => bytes.len(),
            ChunkBody::Slice(bytes) => bytes.len(),
            ChunkBody::Texture(tex) => rtex_encoded_len(tex),
            ChunkBody::StaticVerts(verts) => verts.len() * size_of::<PackedStaticVertex>(),
            ChunkBody::SkinnedVerts(verts) => verts.len() * size_of::<PackedSkinnedVertex>(),
            ChunkBody::Indices(indices) => std::mem::size_of_val(*indices),
        }
    }

    fn write_to(&self, w: &mut impl Write) -> std::io::Result<()> {
        match self {
            ChunkBody::Owned(bytes) => w.write_all(bytes),
            ChunkBody::Slice(bytes) => w.write_all(bytes),
            ChunkBody::Texture(tex) => write_rtex(w, tex),
            ChunkBody::StaticVerts(verts) => write_packed::<_, PackedStaticVertex>(w, verts),
            ChunkBody::SkinnedVerts(verts) => write_packed::<_, PackedSkinnedVertex>(w, verts),
            ChunkBody::Indices(indices) => w.write_all(cast_slice(indices)),
        }
    }

    /// Materializa el cuerpo (lo usa la compresión por chunk).
    fn to_vec(&self) -> std::io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(self.len());
        self.write_to(&mut out)?;
        Ok(out)
    }
}

/// Encodes vertices in bounded batches, without a second full copy of the mesh.
fn write_packed<V, P>(w: &mut impl Write, vertices: &[V]) -> std::io::Result<()>
where
    P: Pod + for<'a> From<&'a V>,
{
    let mut batch: Vec<P> = Vec::with_capacity(vertices.len().min(4096));
    for chunk in vertices.chunks(4096) {
        batch.clear();
        batch.extend(chunk.iter().map(P::from));
        w.write_all(cast_slice(&batch))?;
    }
    Ok(())
}

/// Escritura atómica: `.tmp` → rename.
pub fn write_raiasset_atomic(path: &std::path::Path, input: &BakeInput) -> std::io::Result<()> {
    let tmp = path.with_extension("raiasset.tmp");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    {
        let mut f = std::fs::File::create(&tmp)?;
        write_raiasset(&mut f, input)?;
        f.sync_all()?;
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}
