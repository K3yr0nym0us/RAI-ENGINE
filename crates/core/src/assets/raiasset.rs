//! Contenedor binario `.raiasset` — Header + tabla de chunks + blobs.

use std::collections::HashMap;
use std::io::Write;

use super::mesh::{SkinnedMeshVertex, StaticMeshVertex};
use super::rtex::{RtexData, read_rtex, write_rtex};
use bytemuck::{Pod, cast_slice};

pub const RAIA_MAGIC: &[u8; 4] = b"RAIA";
/// Sube al cambiar el bake (chunks LZ4 con entrada de directorio de 32 B; sobre
/// texturas BC7/BC5, LODs horneados, tangentes MikkTSpace y meshopt).
/// v13: mapas de datos (MR/AO/normales) ya no se reescriben a sRGB al importar
/// (el shader decodifica sRGB→lineal solo albedo/emisivo y reconstruye la
/// normal BC5 en lineal), y el chunk `Material` guarda `normal_scale`.
/// Los assets v12 quedan reusables solo si se rehornean: sin rebake conservarían
/// los bytes de datos inflados por la curva.
/// v15: las primitivas skinned del bake por recorrido de nodos quedan en el
/// espacio de la malla (sin el mundo acumulado), como manda la paleta glTF;
/// antes una raíz de escena girada (Sketchfab −90°X) las horneaba tumbadas.
/// Los assets v14 con ese layout conservan los vértices girados sin rebake.
/// v16: el jugador por defecto pasa de malla estática a skinned (su fuente es
/// ahora un GLB con esqueleto humanoide); sin clips propios, el esqueleto y
/// las piezas skinned viajan en el bake para recibir retargets.
/// v17: el parseo glTF acepta canales de rotación cuantizados (I8/I16/U8/U16
/// normalizados), antes descartados en silencio — los clips horneados con
/// v16 perdían sus rotaciones y solo conservaban la traslación de raíz.
pub const RAI_IMPORTER_VERSION: u16 = 17;

pub const ASSET_HEADER_SIZE: usize = 128;
pub const CHUNK_ENTRY_SIZE: usize = 32;
/// Tope estricto del tamaño descomprimido de un chunk `.raiasset`.
/// Los chunks LZ4 son mallas, esqueletos, clips y metadatos; las texturas
/// grandes van sin comprimir. 64 MiB cubre de sobra los assets reales (el chunk
/// comprimido más grande del repo ronda 0,5 MiB) y evita que un prefijo LZ4
/// corrupto reserve memoria arbitraria antes de descomprimir.
pub const MAX_DECOMPRESSED_CHUNK_BYTES: usize = 64 * 1024 * 1024;
/// Prefijo `u32` LE con el tamaño sin comprimir que añade `compress_prepend_size`.
const LZ4_SIZE_PREFIX_BYTES: usize = 4;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetState {
    Importing = 0,
    Ready = 1,
    Failed = 2,
    /// El tier activo ya está horneado y el modelo se puede usar, pero quedan
    /// tiers superiores horneándose en segundo plano. Mientras dure, el editor
    /// mantiene bloqueado el selector de resolución.
    BakingTiers = 3,
}

impl AssetState {
    /// El asset ya se puede servir, aunque queden tiers por hornear.
    pub fn is_usable(self) -> bool {
        matches!(self, Self::Ready | Self::BakingTiers)
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceExt {
    Glb = 0,
    Gltf = 1,
    /// Legado — `.raiasset` antiguos importados desde `.fbx`.
    Fbx = 2,
}

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct AssetFlags: u32 {
        const HAS_PLAY_CHARACTER = 1;
        const HAS_SKINNED        = 2;
        const HAS_SHA256         = 4;
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkType {
    Texture = 1,
    Material = 2,
    MeshPartMeta = 3,
    MeshEditorVert = 4,
    MeshEditorIdx = 5,
    MeshPlayVert = 6,
    MeshPlayIdx = 7,
    MeshSkinnedVert = 8,
    MeshSkinnedIdx = 9,
    Skeleton = 10,
    AnimClip = 11,
    // Variantes simplificadas precalculadas en el bake (solo mallas estáticas).
    MeshEditorLod1Vert = 12,
    MeshEditorLod1Idx = 13,
    MeshEditorLod2Vert = 14,
    MeshEditorLod2Idx = 15,
    MeshPlayLod1Vert = 16,
    MeshPlayLod1Idx = 17,
    MeshPlayLod2Vert = 18,
    MeshPlayLod2Idx = 19,
}

impl ChunkType {
    /// Chunks `(vértices, índices)` de la variante LOD `level` (`1`/`2`) para
    /// `play` (variante de personaje) o para editor. `None` si el nivel no existe.
    pub fn lod_chunks(play: bool, level: usize) -> Option<(ChunkType, ChunkType)> {
        match (play, level) {
            (false, 1) => Some((ChunkType::MeshEditorLod1Vert, ChunkType::MeshEditorLod1Idx)),
            (false, 2) => Some((ChunkType::MeshEditorLod2Vert, ChunkType::MeshEditorLod2Idx)),
            (true, 1) => Some((ChunkType::MeshPlayLod1Vert, ChunkType::MeshPlayLod1Idx)),
            (true, 2) => Some((ChunkType::MeshPlayLod2Vert, ChunkType::MeshPlayLod2Idx)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AssetHeader {
    pub importer_version: u16,
    pub flags: AssetFlags,
    pub category: u8,
    pub source_ext: SourceExt,
    /// Lado del tier gráfico con el que se horneó el asset (`512`, `1024`,
    /// `2048`, `4096`). `0` = cadena completa (assets empaquetados o legados),
    /// que sirve a cualquier tier.
    pub bake_tier: u16,
    pub chunk_count: u16,
    pub material_count: u16,
    pub clip_count: u16,
    pub source_size: u64,
    pub source_mtime_secs: u64,
    pub source_sha256: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct ChunkEntry {
    pub chunk_type: ChunkType,
    pub chunk_index: u32,
    /// El cuerpo va comprimido con LZ4 (`compress_prepend_size`).
    pub compressed: bool,
    pub offset: u64,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct MaterialDesc {
    pub material_index: u32,
    pub texture_chunk_index: u32,
    pub metallic_roughness_texture_chunk_index: u32,
    pub occlusion_texture_chunk_index: u32,
    pub emissive_texture_chunk_index: u32,
    pub normal_texture_chunk_index: u32,
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 3],
    /// glTF `normalTexture.scale` (1.0 si el material no trae normal map o el
    /// asset es anterior a v13). Se persiste tras el nombre para que un chunk
    /// v12 siga leyéndose con el valor por defecto.
    pub normal_scale: f32,
    /// glTF `alphaMode`: 0 = OPAQUE, 1 = MASK, 2 = BLEND (0 si el chunk es
    /// anterior a v14). Sin esto el runtime descartaba en el pase opaco todo
    /// texel con alfa < 0.98 y las tarjetas de pelo (MASK/BLEND) desaparecían
    /// en la entidad colocada aunque el ghost las mostrara completas.
    pub alpha_mode: u8,
    /// glTF `alphaCutoff` para MASK (0.5 por defecto). Ignorado en OPAQUE/BLEND.
    pub alpha_cutoff: f32,
}

#[derive(Clone, Debug)]
pub struct BakeLod {
    pub vertices: Vec<StaticMeshVertex>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct BakeMeshPart {
    pub part_index: u16,
    pub material_index: u32,
    pub forward_xz: [f32; 2],
    pub local_bounds: ([f32; 3], [f32; 3]),
    pub vertices: Vec<StaticMeshVertex>,
    pub indices: Vec<u32>,
    /// LOD1 y LOD2 precalculados con meshopt. `None` si la parte no los merece
    /// o si el asset se horneó antes de existir esta función.
    pub lods: [Option<BakeLod>; 2],
}

#[derive(Clone, Debug)]
pub struct BakeSkinnedPart {
    pub part_index: u16,
    pub name: String,
    pub material_index: u32,
    pub vertices: Vec<SkinnedMeshVertex>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct ImportedAnimationClip {
    pub name: String,
    pub duration_s: f32,
    pub fps: f32,
    pub blob: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct ImportedSkeleton {
    pub blob: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct BakeInput {
    pub category: u8,
    pub source_ext: SourceExt,
    pub source_size: u64,
    pub source_mtime_secs: u64,
    pub source_sha256: Option<[u8; 32]>,
    /// Lado del tier del bake (`0` = cadena completa).
    pub bake_tier: u16,
    pub textures: Vec<RtexData>,
    pub materials: Vec<MaterialDesc>,
    pub editor_parts: Vec<BakeMeshPart>,
    pub play_parts: Option<Vec<BakeMeshPart>>,
    pub skinned_parts: Option<Vec<BakeSkinnedPart>>,
    pub skeleton: Option<ImportedSkeleton>,
    pub clips: Vec<ImportedAnimationClip>,
}

#[derive(Clone, Debug)]
pub struct RaiassetFile {
    pub header: AssetHeader,
    pub chunks: Vec<ChunkEntry>,
    pub raw_bytes: Vec<u8>,
    /// Cuerpos descomprimidos por LZ4, indexados por `ChunkEntry::offset`.
    decompressed: HashMap<u64, Vec<u8>>,
}

fn write_string(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "string demasiado largo")
    })?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(bytes)
}

/// Copia un bloque Pod a un `Vec<T>` con un único `memcpy`: sin buffer intermedio
/// ni copia elemento a elemento. No exige que `data` esté alineado.
fn read_pod_vec<T: Pod>(data: &[u8]) -> std::io::Result<Vec<T>> {
    let elem = std::mem::size_of::<T>();
    if elem == 0 || !data.len().is_multiple_of(elem) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "tamaño de chunk no alineado",
        ));
    }
    let mut out = vec![T::zeroed(); data.len() / elem];
    bytemuck::cast_slice_mut::<T, u8>(&mut out).copy_from_slice(data);
    Ok(out)
}

fn write_mesh_part_meta(
    w: &mut impl Write,
    part_index: u16,
    variant: u8,
    material_index: u32,
    forward_xz: [f32; 2],
    bounds: ([f32; 3], [f32; 3]),
    name: &str,
) -> std::io::Result<()> {
    w.write_all(&part_index.to_le_bytes())?;
    w.write_all(&[variant, 0])?;
    w.write_all(&material_index.to_le_bytes())?;
    for f in forward_xz {
        w.write_all(&f.to_le_bytes())?;
    }
    for f in bounds.0 {
        w.write_all(&f.to_le_bytes())?;
    }
    for f in bounds.1 {
        w.write_all(&f.to_le_bytes())?;
    }
    write_string(w, name)
}

fn write_material_chunk(w: &mut impl Write, mat: &MaterialDesc) -> std::io::Result<()> {
    w.write_all(&mat.material_index.to_le_bytes())?;
    w.write_all(&mat.texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.metallic_roughness_texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.occlusion_texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.emissive_texture_chunk_index.to_le_bytes())?;
    w.write_all(&mat.normal_texture_chunk_index.to_le_bytes())?;
    for v in mat.base_color_factor {
        w.write_all(&v.to_le_bytes())?;
    }
    for v in mat.emissive_factor {
        w.write_all(&v.to_le_bytes())?;
    }
    write_string(w, &mat.name)?;
    // Tras el nombre: un lector viejo ignora el sufijo y uno nuevo puede leer
    // chunks v12 sin él (defecto 1.0).
    w.write_all(&mat.normal_scale.to_le_bytes())?;
    // Sufijo v14: alphaMode + alphaCutoff (los chunks v13 acaban en normal_scale).
    w.write_all(&[mat.alpha_mode])?;
    w.write_all(&mat.alpha_cutoff.to_le_bytes())
}

pub fn read_material_chunk(data: &[u8]) -> std::io::Result<MaterialDesc> {
    if data.len() < 24 + 16 + 12 + 2 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "material chunk incompleto",
        ));
    }
    let material_index = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let texture_chunk_index = u32::from_le_bytes(data[4..8].try_into().unwrap());
    let metallic_roughness_texture_chunk_index =
        u32::from_le_bytes(data[8..12].try_into().unwrap());
    let occlusion_texture_chunk_index = u32::from_le_bytes(data[12..16].try_into().unwrap());
    let emissive_texture_chunk_index = u32::from_le_bytes(data[16..20].try_into().unwrap());
    let normal_texture_chunk_index = u32::from_le_bytes(data[20..24].try_into().unwrap());
    let mut off = 24usize;
    let read_f32 = |off: &mut usize| -> std::io::Result<f32> {
        let bytes: [u8; 4] = data
            .get(*off..*off + 4)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "material truncado")
            })?
            .try_into()
            .unwrap();
        *off += 4;
        Ok(f32::from_le_bytes(bytes))
    };
    let base_color_factor = [
        read_f32(&mut off)?,
        read_f32(&mut off)?,
        read_f32(&mut off)?,
        read_f32(&mut off)?,
    ];
    let emissive_factor = [
        read_f32(&mut off)?,
        read_f32(&mut off)?,
        read_f32(&mut off)?,
    ];
    let name_len = u16::from_le_bytes(
        data.get(off..off + 2)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "material sin nombre")
            })?
            .try_into()
            .unwrap(),
    ) as usize;
    off += 2;
    let name =
        std::str::from_utf8(data.get(off..off + name_len).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "nombre truncado")
        })?)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "nombre utf8 inválido"))?
        .to_string();
    off += name_len;
    // Sufijo v13 opcional: chunks anteriores no lo traen y valen 1.0.
    let normal_scale = data
        .get(off..off + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(f32::from_le_bytes)
        .filter(|scale| scale.is_finite())
        .unwrap_or(1.0);
    // Sufijo v14 opcional (mode: u8 + cutoff: f32 tras normal_scale): los
    // chunks v13 no lo traen y valen OPAQUE/0.5 (comportamiento histórico).
    let alpha_mode = data
        .get(off + 4)
        .copied()
        .filter(|mode| *mode <= 2)
        .unwrap_or(0);
    let alpha_cutoff = data
        .get(off + 5..off + 9)
        .and_then(|bytes| bytes.try_into().ok())
        .map(f32::from_le_bytes)
        .filter(|cutoff| cutoff.is_finite())
        .unwrap_or(0.5);
    Ok(MaterialDesc {
        material_index,
        texture_chunk_index,
        metallic_roughness_texture_chunk_index,
        occlusion_texture_chunk_index,
        emissive_texture_chunk_index,
        normal_texture_chunk_index,
        name,
        base_color_factor,
        emissive_factor,
        normal_scale,
        alpha_mode,
        alpha_cutoff,
    })
}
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
        w.write_all(&(entry.chunk_type as u32).to_le_bytes())?;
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
            ChunkBody::Texture(tex) => super::rtex::rtex_encoded_len(tex),
            ChunkBody::StaticVerts(verts) => std::mem::size_of_val(*verts),
            ChunkBody::SkinnedVerts(verts) => std::mem::size_of_val(*verts),
            ChunkBody::Indices(indices) => std::mem::size_of_val(*indices),
        }
    }

    fn write_to(&self, w: &mut impl Write) -> std::io::Result<()> {
        match self {
            ChunkBody::Owned(bytes) => w.write_all(bytes),
            ChunkBody::Slice(bytes) => w.write_all(bytes),
            ChunkBody::Texture(tex) => write_rtex(w, tex),
            ChunkBody::StaticVerts(verts) => w.write_all(cast_slice(verts)),
            ChunkBody::SkinnedVerts(verts) => w.write_all(cast_slice(verts)),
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
        let chunk_type = match ctype_raw {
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
        let chunk_index = u32::from_le_bytes(bytes[base + 4..base + 8].try_into().unwrap());
        let compressed = bytes[base + 8] != 0;
        let offset = u64::from_le_bytes(bytes[base + 16..base + 24].try_into().unwrap());
        let size = u64::from_le_bytes(bytes[base + 24..base + 32].try_into().unwrap());
        chunks.push(ChunkEntry {
            chunk_type,
            chunk_index,
            compressed,
            offset,
            size,
        });
    }

    // Descomprime una sola vez los chunks comprimidos: el resto de la API sigue
    // viendo `&[u8]` con el cuerpo en claro.
    let mut decompressed: HashMap<u64, Vec<u8>> = HashMap::new();
    for entry in &chunks {
        if !entry.compressed {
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
        read_pod_vec(self.chunk_data(entry)?)
    }

    pub fn read_skinned_vertices(
        &self,
        entry: &ChunkEntry,
    ) -> std::io::Result<Vec<super::mesh::SkinnedMeshVertex>> {
        read_pod_vec(self.chunk_data(entry)?)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{CompressionType, TextureFormat};

    #[test]
    fn raiasset_compresses_and_restores_chunks() {
        // 256 vértices idénticos: LZ4 lo reduce mucho, y el lector debe devolver
        // exactamente lo mismo por `chunk_data`.
        let vertex = StaticMeshVertex {
            position: [0.5, 1.0, -2.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.25, 0.75],
            tangent: [1.0, 0.0, 0.0, 1.0],
        };
        let count = 256usize;
        let input = BakeInput {
            category: 2,
            source_ext: SourceExt::Glb,
            source_size: 1,
            source_mtime_secs: 1,
            source_sha256: None,
            bake_tier: 0,
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([0.0; 3], [1.0; 3]),
                vertices: vec![vertex; count],
                indices: vec![0; count],
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: vec![],
        };

        let mut buf = Vec::new();
        write_raiasset(&mut buf, &input).unwrap();
        let raw_len = (count * std::mem::size_of::<StaticMeshVertex>()) as u64;

        let file = read_raiasset(buf).unwrap();
        let entry = file.chunks_of_type(ChunkType::MeshEditorVert)[0];
        assert!(entry.compressed, "el chunk de vértices debería comprimirse");
        assert!(
            entry.size < raw_len,
            "no se redujo: {} vs {raw_len}",
            entry.size
        );

        let verts = file.read_editor_vertices(entry).unwrap();
        assert_eq!(verts.len(), count);
        assert_eq!(verts[0].position, vertex.position);
        assert_eq!(verts[count - 1].uv, vertex.uv);
    }

    #[test]
    fn raiasset_minimal_roundtrip() {
        let tex = RtexData {
            width: 2,
            height: 2,
            texture_format: TextureFormat::Rgba8UnormSrgb,
            compression_type: CompressionType::None,
            mips: vec![vec![255u8; 16]],
        };
        let input = BakeInput {
            category: 2,
            source_ext: SourceExt::Glb,
            source_size: 1024,
            source_mtime_secs: 1_700_000_000,
            source_sha256: None,
            bake_tier: 1024,
            textures: vec![tex],
            materials: vec![MaterialDesc {
                material_index: 0,
                texture_chunk_index: 0,
                metallic_roughness_texture_chunk_index: 2,
                occlusion_texture_chunk_index: 3,
                emissive_texture_chunk_index: 4,
                normal_texture_chunk_index: 5,
                name: "mat0".into(),
                base_color_factor: [1.0, 0.8, 0.6, 1.0],
                emissive_factor: [0.1, 0.2, 0.3],
                normal_scale: 2.5,
                alpha_mode: 1,
                alpha_cutoff: 0.25,
            }],
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]),
                vertices: vec![StaticMeshVertex {
                    position: [0.0, 0.0, 0.0],
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0, 0.0],
                    tangent: [1.0, 0.0, 0.0, 1.0],
                }],
                indices: vec![0],
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: vec![],
        };
        let mut buf = Vec::new();
        write_raiasset(&mut buf, &input).unwrap();
        let file = read_raiasset(buf).unwrap();
        assert_eq!(
            RAI_IMPORTER_VERSION, 17,
            "v17: rotaciones glTF cuantizadas (I8/I16/U8/U16) conservadas al parsear clips; v16: jugador por defecto skinned (GLB con esqueleto humanoide); v15: primitivas skinned del bake en espacio de malla (sin mundo acumulado); v14: alphaMode/alphaCutoff en el chunk Material"
        );
        assert_eq!(file.header.importer_version, RAI_IMPORTER_VERSION);
        // Los bytes 14..16 de la cabecera (antes reservados) declaran el tier.
        assert_eq!(file.header.bake_tier, 1024);
        // Los chunks van alineados a 8 B: es lo que permite castear bloques Pod
        // sin copiar en el siguiente paso del contenedor.
        for entry in &file.chunks {
            assert_eq!(entry.offset % 8, 0, "chunk desalineado: {entry:?}");
            assert!(entry.offset + entry.size <= file.raw_bytes.len() as u64);
        }
        assert!(!file.chunks_of_type(ChunkType::MeshEditorVert).is_empty());
        let mats = file.chunks_of_type(ChunkType::Material);
        assert_eq!(mats.len(), 1);
        let m = crate::assets::read_material_chunk(file.chunk_data(mats[0]).unwrap()).unwrap();
        assert_eq!(m.normal_texture_chunk_index, 5);
        assert_eq!(
            m.normal_scale, 2.5,
            "glTF normalTexture.scale persiste en el chunk"
        );
        assert_eq!(m.alpha_mode, 1, "glTF alphaMode persiste en el chunk");
        assert_eq!(
            m.alpha_cutoff, 0.25,
            "glTF alphaCutoff persiste en el chunk"
        );
        assert_eq!(m.metallic_roughness_texture_chunk_index, 2);
        assert_eq!(m.occlusion_texture_chunk_index, 3);
        assert_eq!(m.emissive_texture_chunk_index, 4);
        let verts = file
            .read_editor_vertices(file.chunks_of_type(ChunkType::MeshEditorVert)[0])
            .unwrap();
        assert_eq!(verts[0].tangent, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn material_chunk_without_v14_suffix_reads_as_opaque() {
        // Un chunk v13 acaba tras normal_scale: sin sufijo alfa debe valer
        // OPAQUE/0.5 (comportamiento histórico) y conservar normal_scale.
        let desc = MaterialDesc {
            material_index: 7,
            texture_chunk_index: 0,
            metallic_roughness_texture_chunk_index: u32::MAX,
            occlusion_texture_chunk_index: u32::MAX,
            emissive_texture_chunk_index: u32::MAX,
            normal_texture_chunk_index: u32::MAX,
            name: "mat".into(),
            base_color_factor: [1.0; 4],
            emissive_factor: [0.0; 3],
            normal_scale: 1.75,
            alpha_mode: 2,
            alpha_cutoff: 0.1,
        };
        let mut buf = Vec::new();
        write_material_chunk(&mut buf, &desc).unwrap();
        let legacy = &buf[..buf.len() - 5];
        let m = read_material_chunk(legacy).unwrap();
        assert_eq!(m.normal_scale, 1.75);
        assert_eq!(m.alpha_mode, 0, "sin sufijo v14: OPAQUE");
        assert_eq!(m.alpha_cutoff, 0.5);
    }

    fn compressed_vertex_input(count: usize) -> BakeInput {
        let vertex = StaticMeshVertex {
            position: [0.5, 1.0, -2.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.25, 0.75],
            tangent: [1.0, 0.0, 0.0, 1.0],
        };
        BakeInput {
            category: 2,
            source_ext: SourceExt::Glb,
            source_size: 1,
            source_mtime_secs: 1,
            source_sha256: None,
            bake_tier: 0,
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([0.0; 3], [1.0; 3]),
                vertices: vec![vertex; count],
                indices: vec![0; count],
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: vec![],
        }
    }

    #[test]
    fn malicious_lz4_prepended_size_is_rejected_without_allocating() {
        let mut buf = Vec::new();
        write_raiasset(&mut buf, &compressed_vertex_input(256)).unwrap();
        let file = read_raiasset(buf.clone()).unwrap();
        let entry = file.chunks_of_type(ChunkType::MeshEditorVert)[0];
        assert!(entry.compressed, "el chunk de vértices debería comprimirse");
        let offset = usize::try_from(entry.offset).unwrap();

        let oversized = u32::try_from(MAX_DECOMPRESSED_CHUNK_BYTES + 1).unwrap();
        let under_cap_but_impossible = u32::try_from(MAX_DECOMPRESSED_CHUNK_BYTES - 1).unwrap();
        for malicious in [0u32, u32::MAX, oversized, under_cap_but_impossible] {
            let mut corrupted = buf.clone();
            corrupted[offset..offset + 4].copy_from_slice(&malicious.to_le_bytes());
            let error =
                read_raiasset(corrupted).expect_err("malicious prepended size must be rejected");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
            assert!(error.to_string().contains("LZ4"), "{error}");
        }
    }

    #[test]
    fn malformed_chunk_bounds_are_rejected_as_invalid_data() {
        let mut buf = Vec::new();
        write_raiasset(&mut buf, &compressed_vertex_input(256)).unwrap();
        let file = read_raiasset(buf.clone()).unwrap();
        let index = file
            .chunks
            .iter()
            .position(|chunk| chunk.chunk_type == ChunkType::MeshEditorVert)
            .expect("vertex chunk present");
        let dir_entry = ASSET_HEADER_SIZE + index * CHUNK_ENTRY_SIZE;

        for (offset, size) in [(u64::MAX, 8u64), (16, u64::MAX), (buf.len() as u64 - 2, 8)] {
            let mut corrupted = buf.clone();
            corrupted[dir_entry + 16..dir_entry + 24].copy_from_slice(&offset.to_le_bytes());
            corrupted[dir_entry + 24..dir_entry + 32].copy_from_slice(&size.to_le_bytes());
            let error =
                read_raiasset(corrupted).expect_err("overflowing chunk bounds must be rejected");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
        }

        for (offset, size) in [(u64::MAX, 8u64), (16, u64::MAX), (buf.len() as u64 + 1, 1)] {
            let entry = ChunkEntry {
                chunk_type: ChunkType::MeshEditorVert,
                chunk_index: 0,
                compressed: false,
                offset,
                size,
            };
            let error = file
                .chunk_data(&entry)
                .expect_err("out-of-range chunk_data must be rejected");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
        }
    }
}
