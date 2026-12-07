//! Carga CPU desde `.raiasset` → mallas listas para GPU + `ModelAsset` skinned.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rai_engine_core::assets::{ChunkType, RaiassetFile, read_raiasset};

use crate::engine3d::config_3d::mesh_3d::{CpuModelMeshPart, prepare_cpu_parts_textures_for_gpu};
use crate::engine3d::config_3d::model_asset::{
    MaterialTextureCpu, ModelAsset, SkinnedMeshData, SkinnedMeshPart, empty_rgba_placeholder,
};
use crate::engine3d::mesh::{SkinnedVertex, Vertex};
use crate::engine3d::texture::layer_mip_chain_base_side;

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
    if let Some(side) = layer_mip_chain_base_side(&rtex.mips) {
        Arc::new(MaterialTextureCpu {
            rgba: empty_rgba_placeholder(),
            width: side,
            height: side,
            layer_mips: Some(Arc::new(rtex.mips)),
        })
    } else {
        let rgba = rtex
            .mips
            .first()
            .cloned()
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| vec![255, 255, 255, 255]);
        Arc::new(MaterialTextureCpu {
            rgba: Arc::from(rgba),
            width: rtex.width,
            height: rtex.height,
            layer_mips: None,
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
        let vertices: Vec<Vertex> = static_verts
            .iter()
            .map(|v| Vertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                tangent: v.tangent,
            })
            .collect();
        let indices = file.read_indices(idx_entry).map_err(|e| e.to_string())?;
        let texture = material_texture_for_index(file, material_index);
        let desc = material_descs.get(&material_index);
        let (base_color_factor, emissive_factor) = desc
            .map(|d| (d.base_color_factor, d.emissive_factor))
            .unwrap_or(([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0]));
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
        let vertices: Vec<SkinnedVertex> = skinned_verts
            .iter()
            .map(|v| SkinnedVertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                tangent: v.tangent,
                joints: v.joints,
                weights: v.weights,
            })
            .collect();
        let indices = file.read_indices(idx_entry).map_err(|e| e.to_string())?;

        let material_index = mesh_part_meta(file, part_index, 2)
            .and_then(|data| data.get(4..8))
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .unwrap_or(0);

        let tex = material_texture_for_index(file, material_index);
        let rgba = tex.effective_rgba().to_vec();
        let width = tex.width;
        let height = tex.height;
        let (base_color_factor, emissive_factor) = material_desc_map(file)
            .get(&material_index)
            .map(|d| (d.base_color_factor, d.emissive_factor))
            .unwrap_or(([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0]));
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

/// `true` si el `.raiasset` se horneó con mallas skinned (`HAS_SKINNED` en la cabecera).
///
/// Lee solo la cabecera (128 B) para decidir si una entidad nueva debe enlazar el
/// skinning sin cargar todos los chunks en memoria.
pub fn raiasset_has_skinned(path: &Path) -> bool {
    use std::io::Read;

    use rai_engine_core::assets::{ASSET_HEADER_SIZE, AssetFlags, RAIA_MAGIC};
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; ASSET_HEADER_SIZE];
    if file.read_exact(&mut header).is_err() || &header[0..4] != RAIA_MAGIC {
        return false;
    }
    let flags = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
    AssetFlags::from_bits_truncate(flags).contains(AssetFlags::HAS_SKINNED)
}

pub fn load_raiasset_cpu(path: &Path) -> Result<LoadedRaiassetCpu, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = read_raiasset(&bytes).map_err(|e| e.to_string())?;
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

    let loaded = LoadedRaiassetCpu {
        editor_parts,
        play_parts,
        anim_asset,
        material_tex_chunks,
    };
    Ok(loaded)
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
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 7,
                forward_xz: [0.0, 1.0],
                local_bounds: ([0.0; 3], [1.0; 3]),
                vertices: Vec::new(),
                indices: Vec::new(),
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
        let file = read_raiasset(&buf).expect("read");

        let editor = mesh_part_meta(&file, 0, 0).expect("editor meta");
        assert_eq!(material_of(editor), 7);
        let skinned = mesh_part_meta(&file, 0, 2).expect("skinned meta");
        assert_eq!(material_of(skinned), 2);
        assert!(mesh_part_meta(&file, 0, 1).is_none());
        assert!(mesh_part_meta(&file, 1, 2).is_none());
    }
}
