//! Bake de modelos CPU → `.raiasset` binario.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rai_engine_core::assets::{
    BakeInput, BakeMeshPart, BakeSkinnedPart, CompressionType, MaterialDesc, RAI_IMPORTER_VERSION,
    RtexData, SourceExt, TextureFormat, write_raiasset_atomic,
};

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::config_3d::model_asset::{MaterialTextureCpu, ModelAsset};
use crate::engine3d::mesh::{SkinnedVertex, Vertex};

fn source_ext_from_path(path: &Path) -> SourceExt {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "gltf" => SourceExt::Gltf,
        "fbx" => SourceExt::Fbx,
        _ => SourceExt::Glb,
    }
}

fn category_to_u8(category: Option<&str>) -> u8 {
    match category {
        Some("character") => 0,
        Some("environment") => 1,
        _ => 2,
    }
}

/// Los bytes son RGBA8 sin conversión de color: el `.rtex` solo admite la etiqueta
/// `Rgba8UnormSrgb`, pero en GPU se suben a un array `R8G8B8A8_UNORM` y la lectura
/// lineal la hace el shader. Se conservan los mips CPU (generados con `imageops`)
/// para el bake/precarga; en tiempo de ejecución la cadena se regenera con blits.
fn texture_to_rtex(tex: &MaterialTextureCpu) -> RtexData {
    let mips = if let Some(chain) = &tex.layer_mips {
        chain.iter().cloned().collect()
    } else {
        vec![tex.rgba.to_vec()]
    };
    RtexData {
        width: tex.width,
        height: tex.height,
        texture_format: TextureFormat::Rgba8UnormSrgb,
        compression_type: CompressionType::None,
        mips,
    }
}

fn collect_textures_from_editor_and_play(
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
) -> (Vec<RtexData>, Vec<MaterialDesc>) {
    fn tex_key(tex: &Arc<MaterialTextureCpu>) -> usize {
        Arc::as_ptr(tex) as usize
    }
    fn ensure_tex(
        textures: &mut Vec<RtexData>,
        tex_index: &mut HashMap<usize, u32>,
        tex: &Arc<MaterialTextureCpu>,
    ) -> u32 {
        let key = tex_key(tex);
        if let Some(&idx) = tex_index.get(&key) {
            return idx;
        }
        let idx = textures.len() as u32;
        textures.push(texture_to_rtex(tex.as_ref()));
        tex_index.insert(key, idx);
        idx
    }

    let mut by_material: HashMap<u32, &CpuModelMeshPart> = HashMap::new();
    for part in editor_parts.iter().chain(play_parts.into_iter().flatten()) {
        by_material.entry(part.material_index).or_insert(part);
    }
    let mut material_indices: Vec<u32> = by_material.keys().copied().collect();
    material_indices.sort_unstable();

    let mut textures: Vec<RtexData> = Vec::new();
    let mut tex_index: HashMap<usize, u32> = HashMap::new();
    let mut materials: Vec<MaterialDesc> = Vec::with_capacity(material_indices.len());

    for mi in material_indices {
        let part = by_material[&mi];
        let texture_chunk_index = ensure_tex(&mut textures, &mut tex_index, &part.texture);
        let metallic_roughness_texture_chunk_index = part
            .metallic_roughness_texture
            .as_ref()
            .map(|t| ensure_tex(&mut textures, &mut tex_index, t))
            .unwrap_or(u32::MAX);
        let occlusion_texture_chunk_index = part
            .occlusion_texture
            .as_ref()
            .map(|t| ensure_tex(&mut textures, &mut tex_index, t))
            .unwrap_or(u32::MAX);
        let emissive_texture_chunk_index = part
            .emissive_texture
            .as_ref()
            .map(|t| ensure_tex(&mut textures, &mut tex_index, t))
            .unwrap_or(u32::MAX);
        let normal_texture_chunk_index = part
            .normal_texture
            .as_ref()
            .map(|t| ensure_tex(&mut textures, &mut tex_index, t))
            .unwrap_or(u32::MAX);
        if normal_texture_chunk_index != u32::MAX
            || metallic_roughness_texture_chunk_index != u32::MAX
            || occlusion_texture_chunk_index != u32::MAX
            || emissive_texture_chunk_index != u32::MAX
        {
            log::info!(
                "[bake] material {mi}: albedo={} mr={} ao={} emissive={} normal={}",
                texture_chunk_index,
                metallic_roughness_texture_chunk_index,
                occlusion_texture_chunk_index,
                emissive_texture_chunk_index,
                normal_texture_chunk_index
            );
        }
        materials.push(MaterialDesc {
            material_index: mi,
            texture_chunk_index,
            metallic_roughness_texture_chunk_index,
            occlusion_texture_chunk_index,
            emissive_texture_chunk_index,
            normal_texture_chunk_index,
            name: format!("material_{mi}"),
            base_color_factor: part.base_color_factor,
            emissive_factor: part.emissive_factor,
        });
    }

    (textures, materials)
}

fn part_to_bake(part: &CpuModelMeshPart, part_index: u16) -> BakeMeshPart {
    let vertices: Vec<rai_engine_core::assets::StaticMeshVertex> = part
        .vertices
        .iter()
        .map(|v| rai_engine_core::assets::StaticMeshVertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
        })
        .collect();
    BakeMeshPart {
        part_index,
        material_index: part.material_index,
        forward_xz: [part.forward_xz.x, part.forward_xz.y],
        local_bounds: part.local_bounds,
        vertices,
        indices: part.indices.clone(),
    }
}

fn skinned_part_to_bake(
    name: &str,
    material_index: u32,
    part_index: u16,
    vertices: &[SkinnedVertex],
    indices: &[u32],
) -> BakeSkinnedPart {
    let verts: Vec<rai_engine_core::assets::SkinnedMeshVertex> = vertices
        .iter()
        .map(|v| rai_engine_core::assets::SkinnedMeshVertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
            joints: v.joints,
            weights: v.weights,
        })
        .collect();
    BakeSkinnedPart {
        part_index,
        name: name.to_string(),
        material_index,
        vertices: verts,
        indices: indices.to_vec(),
    }
}

/// Construye `BakeInput` desde el bundle de precarga CPU.
pub fn build_bake_input(
    source_path: &Path,
    category: Option<&str>,
    editor_parts: &[CpuModelMeshPart],
    play_parts: Option<&[CpuModelMeshPart]>,
    anim_asset: Option<&ModelAsset>,
) -> BakeInput {
    let (source_size, source_mtime_secs) = super::registry::source_fingerprint(source_path);

    let (textures, materials) = collect_textures_from_editor_and_play(editor_parts, play_parts);

    let editor_bake: Vec<BakeMeshPart> = editor_parts
        .iter()
        .enumerate()
        .map(|(i, p)| part_to_bake(p, i as u16))
        .collect();

    let play_bake = play_parts.map(|parts| {
        parts
            .iter()
            .enumerate()
            .map(|(i, p)| part_to_bake(p, i as u16))
            .collect::<Vec<_>>()
    });

    let skinned_parts = anim_asset.map(|asset| {
        asset
            .parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                skinned_part_to_bake(
                    &part.name,
                    part.material_index,
                    i as u16,
                    &part.mesh.vertices,
                    &part.mesh.indices,
                )
            })
            .collect::<Vec<_>>()
    });

    let skeleton = anim_asset.map(|asset| rai_engine_core::assets::ImportedSkeleton {
        blob: super::model_asset_blob::serialize_skeleton(asset),
    });

    let clips = anim_asset
        .map(|asset| {
            asset
                .clips
                .iter()
                .map(|clip| rai_engine_core::assets::ImportedAnimationClip {
                    name: clip.name.clone(),
                    duration_s: clip.duration_s,
                    fps: clip.fps,
                    blob: super::model_asset_blob::serialize_animation_clip(clip),
                })
                .collect()
        })
        .unwrap_or_default();

    BakeInput {
        category: category_to_u8(category),
        source_ext: source_ext_from_path(source_path),
        source_size,
        source_mtime_secs,
        source_sha256: None,
        textures,
        materials,
        editor_parts: editor_bake,
        play_parts: play_bake,
        skinned_parts,
        skeleton,
        clips,
    }
}

pub fn bake_to_raiasset(raiasset_path: &Path, input: &BakeInput) -> Result<(), String> {
    write_raiasset_atomic(raiasset_path, input).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn current_importer_version() -> u16 {
    RAI_IMPORTER_VERSION
}

// Silence unused import warning for Vertex used in type inference paths
#[allow(dead_code)]
fn _vertex_layout_check(_: &Vertex) {}
