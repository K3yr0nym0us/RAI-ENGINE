//! Carga CPU desde `.raiasset` → mallas listas para GPU + `ModelAsset` skinned.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rai_engine_core::assets::{ChunkType, RaiassetFile, TextureFormat, read_raiasset};

use crate::engine3d::config_3d::mesh_3d::{
    CpuModelLod, CpuModelMeshPart, prepare_cpu_parts_textures_for_gpu,
};
use crate::engine3d::config_3d::model_asset::{
    MaterialTextureCpu, ModelAsset, SkinnedMeshData, SkinnedMeshPart, empty_rgba_placeholder,
};
use crate::engine3d::mesh::{SkinnedVertex, Vertex};
use crate::engine3d::texture::{EncodedMipChain, layer_mip_chain_base_side};

use super::model_asset_blob::{deserialize_animation_clip, deserialize_skeleton};

pub struct LoadedRaiassetCpu {
    pub editor_parts: Vec<CpuModelMeshPart>,
    pub play_parts: Option<Vec<CpuModelMeshPart>>,
    pub anim_asset: Option<Arc<ModelAsset>>,
    /// `material_index` GLB → índice de chunk de textura en el `.raiasset`.
    pub material_tex_chunks: HashMap<u32, u32>,
}

/// Mapa material GLB → chunk de textura desde chunks `Material` del `.raiasset`.
pub fn material_texture_chunk_map(file: &RaiassetFile) -> HashMap<u32, u32> {
    material_desc_map(file)
        .into_iter()
        .map(|(k, v)| (k, v.texture_chunk_index))
        .collect()
}

pub fn material_desc_map(
    file: &RaiassetFile,
) -> HashMap<u32, rai_engine_core::assets::MaterialDesc> {
    let mut map = HashMap::new();
    for entry in file
        .chunks
        .iter()
        .filter(|c| c.chunk_type == ChunkType::Material)
    {
        let Ok(data) = file.chunk_data(entry) else {
            continue;
        };
        if let Ok(desc) = rai_engine_core::assets::read_material_chunk(data) {
            map.insert(desc.material_index, desc);
        }
    }
    map
}

/// Meta de pieza (`MeshPartMeta`) por índice y variante: 0 = editor, 1 = jugador,
/// 2 = skinned. Las tres variantes comparten `chunk_index`, así que sin filtrar la
/// variante se toma el material de otra malla (texturas equivocadas).
fn mesh_part_meta(file: &RaiassetFile, part_index: u32, variant: u8) -> Option<&[u8]> {
    file.chunks
        .iter()
        .filter(|c| c.chunk_type == ChunkType::MeshPartMeta && c.chunk_index == part_index)
        .find_map(|c| {
            let data = file.chunk_data(c).ok()?;
            (data.get(2).copied() == Some(variant)).then_some(data)
        })
}

fn rtex_to_material_texture(
    file: &RaiassetFile,
    texture_chunk_index: u32,
) -> Arc<MaterialTextureCpu> {
    let entry = file
        .chunks
        .iter()
        .find(|c| c.chunk_type == ChunkType::Texture && c.chunk_index == texture_chunk_index)
        .expect("texture chunk missing");
    let rtex = file.read_texture(entry).expect("rtex read");
    // El `.raiasset` guarda BC7 (mapas de color) y BC5 (normal maps): los arrays
    // de modelos y de normales ya tienen esos formatos, así que los bloques van
    // directos a la GPU (sin `bcdec_rs` a RGBA ni recomprimir). El resto de
    // formatos sigue por RGBA para poder escalarlos o blitearlos: BC1 (solo
    // del cook de build, sin array propio) se decodifica vía core.
    if matches!(
        rtex.texture_format,
        TextureFormat::Bc7Unorm | TextureFormat::Bc5Unorm
    ) && EncodedMipChain::is_valid(rtex.width, rtex.texture_format, &rtex.mips)
    {
        let format = rtex.texture_format;
        let chain = EncodedMipChain::new(rtex.width, format, rtex.mips)
            .expect("cadena comprimida validada");
        return Arc::new(MaterialTextureCpu {
            rgba: empty_rgba_placeholder(),
            width: chain.side,
            height: chain.side,
            layer_mips: None,
            encoded_chain: Some(Arc::new(chain)),
        });
    }
    let mips = super::bcn::decode_rtex_mips(&rtex);
    if let Some(side) = layer_mip_chain_base_side(&mips) {
        Arc::new(MaterialTextureCpu {
            rgba: empty_rgba_placeholder(),
            width: side,
            height: side,
            layer_mips: Some(Arc::new(mips)),
            encoded_chain: None,
        })
    } else {
        let rgba = mips
            .first()
            .cloned()
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| vec![255, 255, 255, 255]);
        Arc::new(MaterialTextureCpu {
            rgba: Arc::from(rgba),
            width: rtex.width,
            height: rtex.height,
            layer_mips: None,
            encoded_chain: None,
        })
    }
}

fn material_texture_for_index(file: &RaiassetFile, material_index: u32) -> Arc<MaterialTextureCpu> {
    let descs = material_desc_map(file);
    if let Some(desc) = descs.get(&material_index) {
        return rtex_to_material_texture(file, desc.texture_chunk_index);
    }
    rtex_to_material_texture(file, 0)
}

fn optional_texture_chunk(
    file: &RaiassetFile,
    chunk_index: u32,
) -> Option<Arc<MaterialTextureCpu>> {
    if chunk_index == u32::MAX {
        return None;
    }
    Some(rtex_to_material_texture(file, chunk_index))
}

fn load_static_parts(
    file: &RaiassetFile,
    vert_type: ChunkType,
    idx_type: ChunkType,
) -> Result<Vec<CpuModelMeshPart>, String> {
    let variant = if vert_type == ChunkType::MeshPlayVert {
        1
    } else {
        0
    };
    let vert_entries: Vec<_> = file.chunks_of_type(vert_type);
    let mut parts = Vec::with_capacity(vert_entries.len());
    let material_descs = material_desc_map(file);

    for vert_entry in vert_entries {
        let part_index = vert_entry.chunk_index;
        let idx_entry = file
            .chunks
            .iter()
            .find(|c| c.chunk_type == idx_type && c.chunk_index == part_index)
            .ok_or_else(|| format!("índices faltantes para parte {part_index}"))?;

        let meta = mesh_part_meta(file, part_index, variant);

        let (material_index, forward_xz, local_bounds) = if let Some(data) = meta {
            let material_index = u32::from_le_bytes(data[4..8].try_into().unwrap());
            let forward_xz = [
                f32::from_le_bytes(data[8..12].try_into().unwrap()),
                f32::from_le_bytes(data[12..16].try_into().unwrap()),
            ];
            let mut min = [0f32; 3];
            let mut max = [0f32; 3];
            for i in 0..3 {
                min[i] = f32::from_le_bytes(data[16 + i * 4..20 + i * 4].try_into().unwrap());
                max[i] = f32::from_le_bytes(data[28 + i * 4..32 + i * 4].try_into().unwrap());
            }
            (material_index, forward_xz, (min, max))
        } else {
            (0, [0.0, 1.0], ([0.0; 3], [0.0; 3]))
        };

        let static_verts = file
            .read_editor_vertices(vert_entry)
            .map_err(|e| e.to_string())?;
        // `StaticMeshVertex` y `Vertex` tienen el mismo layout Pod: se reutiliza
        // la asignación en vez de copiar vértice a vértice.
        let vertices: Vec<Vertex> = bytemuck::cast_vec(static_verts);
        let indices = file.read_indices(idx_entry).map_err(|e| e.to_string())?;
        // LOD1/LOD2 horneados; las partes que no los merecen no traen ninguno.
        let lods = [1, 2].map(|level| {
            let (vert_ty, idx_ty) = ChunkType::lod_chunks(variant == 1, level)?;
            let vert_entry = file
                .chunks
                .iter()
                .find(|c| c.chunk_type == vert_ty && c.chunk_index == part_index)?;
            let idx_entry = file
                .chunks
                .iter()
                .find(|c| c.chunk_type == idx_ty && c.chunk_index == part_index)?;
            let verts = file.read_editor_vertices(vert_entry).ok()?;
            let indices = file.read_indices(idx_entry).ok()?;
            Some(CpuModelLod {
                vertices: bytemuck::cast_vec(verts),
                indices,
            })
        });
        let texture = material_texture_for_index(file, material_index);
        let desc = material_descs.get(&material_index);
        let (base_color_factor, emissive_factor, normal_scale, alpha_mode, alpha_cutoff) = desc
            .map(|d| {
                (
                    d.base_color_factor,
                    d.emissive_factor,
                    d.normal_scale,
                    d.alpha_mode,
                    d.alpha_cutoff,
                )
            })
            .unwrap_or(([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 1.0, 0, 0.5));
        let metallic_roughness_texture = desc
            .and_then(|d| optional_texture_chunk(file, d.metallic_roughness_texture_chunk_index));
        let occlusion_texture =
            desc.and_then(|d| optional_texture_chunk(file, d.occlusion_texture_chunk_index));
        let emissive_texture =
            desc.and_then(|d| optional_texture_chunk(file, d.emissive_texture_chunk_index));
        let normal_texture =
            desc.and_then(|d| optional_texture_chunk(file, d.normal_texture_chunk_index));
        if let Some(d) = desc
            && d.normal_texture_chunk_index != u32::MAX
            && normal_texture.is_none()
        {
            log::warn!(
                "[raiasset] material {} declara normal map pero no se pudo cargar",
                material_index
            );
        }

        parts.push(CpuModelMeshPart {
            vertices,
            indices,
            lods,
            impostor: None,
            material_index,
            texture,
            metallic_roughness_texture,
            occlusion_texture,
            emissive_texture,
            normal_texture,
            forward_xz: glam::Vec2::new(forward_xz[0], forward_xz[1]),
            local_bounds,
            roughness: -1.0,
            metallic: 0.0,
            ior: 0.0,
            base_color_factor,
            emissive_factor,
            normal_scale,
            alpha_mode,
            alpha_cutoff,
        });
    }

    Ok(parts)
}

fn load_skinned_mesh_stubs(file: &RaiassetFile) -> Result<Vec<SkinnedMeshPart>, String> {
    let mut vert_entries: Vec<_> = file.chunks_of_type(ChunkType::MeshSkinnedVert);
    vert_entries.sort_by_key(|e| e.chunk_index);
    let mut out = Vec::with_capacity(vert_entries.len());

    for vert_entry in vert_entries {
        let part_index = vert_entry.chunk_index;
        let idx_entry = file
            .chunks
            .iter()
            .find(|c| c.chunk_type == ChunkType::MeshSkinnedIdx && c.chunk_index == part_index)
            .ok_or_else(|| format!("skinned idx faltante parte {part_index}"))?;

        let skinned_verts = file
            .read_skinned_vertices(vert_entry)
            .map_err(|e| e.to_string())?;
        // `SkinnedMeshVertex` y `SkinnedVertex` comparten layout Pod.
        let vertices: Vec<SkinnedVertex> = bytemuck::cast_vec(skinned_verts);
        let indices = file.read_indices(idx_entry).map_err(|e| e.to_string())?;

        let material_index = mesh_part_meta(file, part_index, 2)
            .and_then(|data| data.get(4..8))
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .unwrap_or(0);

        let tex = material_texture_for_index(file, material_index);
        // Con la cadena BC7 sin decodificar no hay RGBA embebido que copiar: la
        // capa real la sube `imported_layers` desde la misma cadena. Se deja 1×1
        // para no duplicar la textura en RAM (ni subir un buffer vacío).
        let (rgba, width, height) = if tex.encoded_chain.is_some() {
            (Vec::new(), 1, 1)
        } else {
            (tex.effective_rgba().to_vec(), tex.width, tex.height)
        };
        let (base_color_factor, emissive_factor, normal_scale, alpha_mode, alpha_cutoff) =
            material_desc_map(file)
                .get(&material_index)
                .map(|d| {
                    (
                        d.base_color_factor,
                        d.emissive_factor,
                        d.normal_scale,
                        d.alpha_mode,
                        d.alpha_cutoff,
                    )
                })
                .unwrap_or(([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 1.0, 0, 0.5));
        out.push(SkinnedMeshPart {
            name: String::new(),
            material_index,
            mesh: SkinnedMeshData {
                vertices,
                indices,
                rgba,
                width,
                height,
            },
            mesh_bind_world: glam::Mat4::IDENTITY,
            inverse_bind: vec![],
            base_color_factor,
            emissive_factor,
            normal_scale,
            alpha_mode,
            alpha_cutoff,
        });
    }
    Ok(out)
}

fn load_anim_asset(file: &RaiassetFile) -> Result<Option<Arc<ModelAsset>>, String> {
    let skel_entry = file
        .chunks
        .iter()
        .find(|c| c.chunk_type == ChunkType::Skeleton)
        .cloned();
    let Some(skel_entry) = skel_entry else {
        return Ok(None);
    };
    let skel_bytes = file.chunk_data(&skel_entry).map_err(|e| e.to_string())?;
    let skinned_stubs = load_skinned_mesh_stubs(file)?;
    let mut asset = deserialize_skeleton(skel_bytes, skinned_stubs)?;

    let mut clip_entries: Vec<_> = file.chunks_of_type(ChunkType::AnimClip);
    clip_entries.sort_by_key(|e| e.chunk_index);
    for entry in clip_entries {
        let data = file.chunk_data(entry).map_err(|e| e.to_string())?;
        let clip = deserialize_animation_clip(data)?;
        asset.clips.push(clip);
    }
    Ok(Some(Arc::new(asset)))
}

/// Datos de la cabecera (128 B) que el runtime consulta sin abrir el asset entero.
#[derive(Clone, Copy, Debug)]
pub struct RaiassetHeaderInfo {
    /// Versión de importador con la que se horneó el archivo.
    pub importer_version: u16,
    pub flags: rai_engine_core::assets::AssetFlags,
    /// Lado del tier horneado (`0` = cadena completa).
    pub bake_tier: u16,
    /// Tamaño del archivo fuente al hornear (bytes 24..32 de la cabecera).
    pub source_size: u64,
    /// `mtime` del archivo fuente al hornear, en segundos Unix (bytes 32..40).
    pub source_mtime_secs: u64,
}

/// Lee solo la cabecera del `.raiasset`: versión de importador, flags y la
/// huella de la fuente (tamaño + `mtime`) con la que se horneó.
///
/// Sirve para decisiones que no necesitan los chunks (¿hay skinning?, ¿el bake
/// está obsoleto?) sin volver a leer el asset completo.
pub fn read_raiasset_header(path: &Path) -> Option<RaiassetHeaderInfo> {
    use std::io::Read;

    use rai_engine_core::assets::{ASSET_HEADER_SIZE, AssetFlags, RAI_FORMAT_VERSION, RAIA_MAGIC};
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; ASSET_HEADER_SIZE];
    if file.read_exact(&mut header).is_err() || &header[0..4] != RAIA_MAGIC {
        return None;
    }
    if u16::from_le_bytes([header[4], header[5]]) != RAI_FORMAT_VERSION {
        return None;
    }
    let flags = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
    Some(RaiassetHeaderInfo {
        importer_version: u16::from_le_bytes([header[6], header[7]]),
        flags: AssetFlags::from_bits_truncate(flags),
        bake_tier: u16::from_le_bytes([header[14], header[15]]),
        source_size: u64::from_le_bytes(header[24..32].try_into().unwrap()),
        source_mtime_secs: u64::from_le_bytes(header[32..40].try_into().unwrap()),
    })
}

/// `true` si el `.raiasset` se horneó con mallas skinned (`HAS_SKINNED` en la cabecera).
///
/// Lee solo la cabecera (128 B) para decidir si una entidad nueva debe enlazar el
/// skinning sin cargar todos los chunks en memoria.
pub fn raiasset_has_skinned(path: &Path) -> bool {
    read_raiasset_header(path).is_some_and(|header| {
        header
            .flags
            .contains(rai_engine_core::assets::AssetFlags::HAS_SKINNED)
    })
}

pub fn load_raiasset_cpu(path: &Path) -> Result<LoadedRaiassetCpu, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = read_raiasset(bytes).map_err(|e| e.to_string())?;
    let material_tex_chunks = material_texture_chunk_map(&file);

    let mut editor_parts =
        load_static_parts(&file, ChunkType::MeshEditorVert, ChunkType::MeshEditorIdx)?;
    let mut play_parts = if file
        .header
        .flags
        .contains(rai_engine_core::assets::AssetFlags::HAS_PLAY_CHARACTER)
    {
        Some(load_static_parts(
            &file,
            ChunkType::MeshPlayVert,
            ChunkType::MeshPlayIdx,
        )?)
    } else {
        None
    };
    prepare_cpu_parts_textures_for_gpu(&mut editor_parts);
    if let Some(play) = play_parts.as_mut() {
        prepare_cpu_parts_textures_for_gpu(play);
    }
    let anim_asset = load_anim_asset(&file)?;
    // El bake del raptor demo no se anuncia: ya lo resume la carga de elementos demo.
    if !path.ends_with(super::raptor_bake::DEMO_RAPTOR_RAIASSET) {
        log::debug!(
            "[raiasset] {}: estaticas={} play={} skinned={}",
            path.display(),
            editor_parts.len(),
            play_parts.as_ref().map_or(0, Vec::len),
            anim_asset.as_ref().map_or(0, |a| a.parts.len())
        );
    }

    let loaded = LoadedRaiassetCpu {
        editor_parts,
        play_parts,
        anim_asset,
        material_tex_chunks,
    };
    Ok(loaded)
}

#[cfg(test)]
mod rtex_passthrough_tests {
    use super::*;
    use rai_engine_core::assets::{
        BakeInput, CompressionType, MaterialDesc, RtexData, SourceExt, write_raiasset,
    };

    fn empty_material() -> MaterialDesc {
        MaterialDesc {
            material_index: 0,
            texture_chunk_index: 0,
            metallic_roughness_texture_chunk_index: u32::MAX,
            occlusion_texture_chunk_index: u32::MAX,
            emissive_texture_chunk_index: u32::MAX,
            normal_texture_chunk_index: u32::MAX,
            name: String::new(),
            base_color_factor: [1.0; 4],
            emissive_factor: [0.0; 3],
            normal_scale: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
        }
    }

    fn file_with_texture(texture: RtexData) -> RaiassetFile {
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size: 0,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 0,
            textures: vec![texture],
            materials: vec![empty_material()],
            editor_parts: Vec::new(),
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        let mut buf = Vec::new();
        write_raiasset(&mut buf, &input).expect("write");
        read_raiasset(buf).expect("read")
    }

    /// Cadena BC7 de ceros 16 → 1 con el tamaño de bloque de cada nivel.
    fn bc7_mips(side: u32) -> Vec<Vec<u8>> {
        let mut mips = Vec::new();
        let mut current = side;
        while current >= 1 {
            let blocks = (current as usize).div_ceil(4).pow(2) * 16;
            mips.push(vec![7u8; blocks]);
            if current == 1 {
                break;
            }
            current /= 2;
        }
        mips
    }

    #[test]
    fn load_keeps_bc7_blocks_without_materializing_rgba() {
        let blocks = bc7_mips(16);
        let file = file_with_texture(RtexData {
            width: 16,
            height: 16,
            texture_format: TextureFormat::Bc7Unorm,
            compression_type: CompressionType::None,
            mips: blocks.clone(),
        });

        let tex = rtex_to_material_texture(&file, 0);
        let chain = tex.encoded_chain.as_ref().expect("cadena BC7 conservada");
        assert_eq!(chain.side, 16);
        assert_eq!(chain.format, TextureFormat::Bc7Unorm);
        assert_eq!(chain.mips.as_slice(), blocks.as_slice());
        // Ni RGBA ni mips decodificados: solo los bloques del asset.
        assert!(tex.rgba.is_empty());
        assert!(tex.layer_mips.is_none());
        assert_eq!(tex.effective_rgba(), &[] as &[u8]);
        assert_eq!(tex.width, 16);
        assert!(tex.chain_source().is_some());
    }

    #[test]
    fn load_keeps_bc5_normal_map_blocks_without_materializing_rgba() {
        // Los normal maps BC5 viajan como bloques al array de normales: ni RGBA
        // ni mips decodificados (el canal de la z se reconstruye en GPU).
        let blocks = bc7_mips(16);
        let file = file_with_texture(RtexData {
            width: 16,
            height: 16,
            texture_format: TextureFormat::Bc5Unorm,
            compression_type: CompressionType::None,
            mips: blocks.clone(),
        });

        let tex = rtex_to_material_texture(&file, 0);
        let chain = tex.encoded_chain.as_ref().expect("cadena BC5 conservada");
        assert_eq!(chain.side, 16);
        assert_eq!(chain.format, TextureFormat::Bc5Unorm);
        assert_eq!(chain.mips.as_slice(), blocks.as_slice());
        assert!(tex.rgba.is_empty());
        assert!(tex.layer_mips.is_none());
        assert!(tex.chain_source().is_some());
    }

    #[test]
    fn load_still_decodes_non_bc7_textures() {
        let mips = vec![vec![9u8; 4 * 4 * 4], vec![9u8; 2 * 2 * 4], vec![9u8; 4]];
        let file = file_with_texture(RtexData {
            width: 4,
            height: 4,
            texture_format: TextureFormat::Rgba8UnormSrgb,
            compression_type: CompressionType::None,
            mips,
        });

        let tex = rtex_to_material_texture(&file, 0);
        assert!(tex.encoded_chain.is_none());
        let layer = tex.layer_mips.as_ref().expect("mips RGBA");
        assert_eq!(layer.len(), 3);
        assert_eq!(tex.width, 4);
    }
}

#[cfg(test)]
mod mesh_part_meta_tests {
    use super::*;
    use rai_engine_core::assets::{
        BakeInput, BakeMeshPart, BakeSkinnedPart, SourceExt, write_raiasset,
    };

    fn bake_input() -> BakeInput {
        BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size: 0,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 0,
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 7,
                forward_xz: [0.0, 1.0],
                local_bounds: ([0.0; 3], [1.0; 3]),
                vertices: Vec::new(),
                indices: Vec::new(),
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: Some(vec![BakeSkinnedPart {
                part_index: 0,
                name: "body".to_string(),
                material_index: 2,
                vertices: Vec::new(),
                indices: Vec::new(),
            }]),
            skeleton: None,
            clips: Vec::new(),
        }
    }

    fn material_of(data: &[u8]) -> u32 {
        u32::from_le_bytes(data[4..8].try_into().unwrap())
    }

    #[test]
    fn part_meta_is_matched_by_variant() {
        // Editor y skinned comparten `chunk_index`: sin filtrar la variante el
        // material skinned salía del chunk del editor (textura equivocada).
        let mut buf = Vec::new();
        write_raiasset(&mut buf, &bake_input()).expect("write");
        let file = read_raiasset(buf).expect("read");

        let editor = mesh_part_meta(&file, 0, 0).expect("editor meta");
        assert_eq!(material_of(editor), 7);
        let skinned = mesh_part_meta(&file, 0, 2).expect("skinned meta");
        assert_eq!(material_of(skinned), 2);
        assert!(mesh_part_meta(&file, 0, 1).is_none());
        assert!(mesh_part_meta(&file, 1, 2).is_none());
    }
}

#[cfg(test)]
mod skinned_load_tests {
    //! Un asset con piezas skinned se sirve entero desde el `.raiasset`: la carga
    //! nunca debe volver al importador glTF/FBX (ni decodificar mapas).

    use std::path::PathBuf;

    use glam::Mat4;
    use rai_engine_core::assets::{
        AssetFlags, BakeInput, BakeSkinnedPart, CompressionType, ImportedSkeleton, MaterialDesc,
        RAI_IMPORTER_VERSION, RtexData, SkinnedMeshVertex, SourceExt, write_raiasset,
    };

    use super::*;
    use crate::engine3d::assets::model_asset_blob::serialize_skeleton;
    use crate::engine3d::assets::test_log::{captured_lines, start_capture};

    fn skinned_asset() -> ModelAsset {
        let vertex = SkinnedVertex {
            position: [0.0, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            joints: [0, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        };
        ModelAsset {
            instance_id: crate::engine3d::config_3d::model_asset::next_model_asset_id(),
            path: "test".to_string(),
            joint_parents: vec![None],
            inverse_bind: vec![[[0.0; 4]; 4]],
            bind_local: vec![Mat4::IDENTITY],
            joint_prefix_world: vec![Mat4::IDENTITY],
            joint_names: vec!["root".to_string()],
            parts: vec![SkinnedMeshPart {
                name: "body".to_string(),
                material_index: 0,
                mesh: SkinnedMeshData {
                    vertices: vec![vertex],
                    indices: vec![0],
                    rgba: Vec::new(),
                    width: 1,
                    height: 1,
                },
                mesh_bind_world: Mat4::IDENTITY,
                inverse_bind: vec![[[0.0; 4]; 4]],
                base_color_factor: [1.0; 4],
                emissive_factor: [0.0; 3],
                normal_scale: 1.0,
                alpha_mode: 1,
                alpha_cutoff: 0.25,
            }],
            clips: Vec::new(),
            mesh_normalize: Mat4::IDENTITY,
            facing_forward_xz: glam::Vec2::new(0.0, 1.0),
            joint_gltf_nodes: Vec::new(),
            gltf_scene_parents: HashMap::new(),
            gltf_bind_node_local: HashMap::new(),
            bind_pose_from_ibm: false,
        }
    }

    fn bake_skinned_to_disk(name: &str) -> PathBuf {
        let asset = skinned_asset();
        let vertices: Vec<SkinnedMeshVertex> = asset.parts[0]
            .mesh
            .vertices
            .iter()
            .map(|v| SkinnedMeshVertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                tangent: v.tangent,
                joints: v.joints,
                weights: v.weights,
            })
            .collect();
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size: 0,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 0,
            textures: vec![RtexData {
                width: 1,
                height: 1,
                texture_format: TextureFormat::Rgba8UnormSrgb,
                compression_type: CompressionType::None,
                mips: vec![vec![255u8; 4]],
            }],
            materials: vec![MaterialDesc {
                material_index: 0,
                texture_chunk_index: 0,
                metallic_roughness_texture_chunk_index: u32::MAX,
                occlusion_texture_chunk_index: u32::MAX,
                emissive_texture_chunk_index: u32::MAX,
                normal_texture_chunk_index: u32::MAX,
                name: "body".to_string(),
                base_color_factor: [1.0; 4],
                emissive_factor: [0.0; 3],
                normal_scale: 1.0,
                alpha_mode: 1,
                alpha_cutoff: 0.25,
            }],
            editor_parts: Vec::new(),
            play_parts: None,
            skinned_parts: Some(vec![BakeSkinnedPart {
                part_index: 0,
                name: "body".to_string(),
                material_index: 0,
                vertices,
                indices: vec![0],
            }]),
            skeleton: Some(ImportedSkeleton {
                blob: serialize_skeleton(&asset),
            }),
            clips: Vec::new(),
        };
        let path = std::env::temp_dir().join(format!(
            "rai_skinned_load_{}_{name}.raiasset",
            std::process::id()
        ));
        let mut bytes = Vec::new();
        write_raiasset(&mut bytes, &input).expect("bake");
        std::fs::write(&path, bytes).expect("escribir bake");
        path
    }

    #[test]
    fn baked_skinned_asset_loads_without_gltf_import() {
        let path = bake_skinned_to_disk("sin_gltf");

        let header = read_raiasset_header(&path).expect("cabecera");
        assert_eq!(header.importer_version, RAI_IMPORTER_VERSION);
        assert!(header.flags.contains(AssetFlags::HAS_SKINNED));
        assert!(raiasset_has_skinned(&path));

        start_capture();
        let loaded = load_raiasset_cpu(&path).expect("carga");
        let lines = captured_lines();

        // El bake trae el esqueleto y la pieza: la carga no debe caer al importador.
        let anim = loaded.anim_asset.as_ref().expect("ModelAsset skinned");
        assert_eq!(anim.parts.len(), 1);
        // El alphaMode/alphaCutoff glTF sobrevive al bake (blob v3) y a la carga:
        // sin esto la pieza MASK se dibujaba como OPAQUE y su pelo desaparecía.
        assert_eq!(anim.parts[0].alpha_mode, 1);
        assert_eq!(anim.parts[0].alpha_cutoff, 0.25);
        assert!(
            lines.iter().any(|line| line.contains("[raiasset]")),
            "sin línea [raiasset] no hay nada que demostrar: {lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("[GLTF]")),
            "el asset horneado no debe releer el glTF: {lines:?}"
        );

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn header_reads_version_of_the_file_not_the_current_one() {
        // La entrada del jugador empaquetado sellaba la versión actual aunque el
        // archivo fuera viejo: el rehorneo nunca se disparaba. Se simula un bake
        // anterior parcheando solo la versión de la cabecera.
        let path = bake_skinned_to_disk("version");
        let mut bytes = std::fs::read(&path).expect("leer bake");
        assert_eq!(
            read_raiasset_header(&path)
                .expect("cabecera")
                .importer_version,
            RAI_IMPORTER_VERSION
        );
        let stale = RAI_IMPORTER_VERSION - 1;
        bytes[6..8].copy_from_slice(&stale.to_le_bytes());
        std::fs::write(&path, &bytes).expect("parchear versión");
        assert_eq!(
            read_raiasset_header(&path)
                .expect("cabecera")
                .importer_version,
            stale
        );
        let _ = std::fs::remove_file(path);
        assert!(read_raiasset_header(std::path::Path::new("no_existe.raiasset")).is_none());
    }

    #[test]
    fn missing_raiasset_read_reports_error() {
        let err = match load_raiasset_cpu(std::path::Path::new(
            "definitely_missing_player_mesh.raiasset",
        )) {
            Ok(_) => panic!("missing asset must fail"),
            Err(err) => err,
        };
        assert!(!err.is_empty());
    }

    #[test]
    fn header_exposes_the_source_fingerprint_it_was_baked_from() {
        // La huella (tamaño + mtime de la fuente) viaja en la cabecera para que
        // una sesión nueva pueda reconocer tiers horneados desde otra fuente
        // (p. ej. la copia mejorada) sin depender del registro en memoria.
        let path = bake_skinned_to_disk("huella");
        let mut bytes = std::fs::read(&path).expect("leer bake");
        bytes[24..32].copy_from_slice(&123_456_789u64.to_le_bytes());
        bytes[32..40].copy_from_slice(&1_700_000_000u64.to_le_bytes());
        std::fs::write(&path, &bytes).expect("parchear huella");
        let header = read_raiasset_header(&path).expect("cabecera");
        assert_eq!(header.source_size, 123_456_789);
        assert_eq!(header.source_mtime_secs, 1_700_000_000);
        let _ = std::fs::remove_file(path);
    }
}
