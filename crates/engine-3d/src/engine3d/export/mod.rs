//! GLB 2.0 export of figures and merged/sculpted meshes.
//!
//! The selection is baked into one glTF scene: pivot at the bottom centre of
//! the whole selection (Y up, metres), one node per entity with its translation
//! and rotation, and the entity scale baked into the vertices (non-uniform and
//! mirrored scales transform normals with the inverse transpose and flip the
//! winding). Materials carry the figure colour/textures, surface PBR presets,
//! normal/MR maps and glass alpha (`alphaMode: BLEND` below 0.98).

mod geometry;
#[cfg(test)]
mod tests;
mod textures;
mod writer;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::Vec3;

use crate::engine3d::config_3d::pbr_presets::instance_visual_alpha;
use crate::engine3d::ecs::{EntityId, World};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::EntitySaveRegistry;
use crate::engine3d::mesh::{
    GLASS_ROUGHNESS, OPAQUE_ALPHA_THRESHOLD, figure_glass_alpha, figure_is_glass,
};

use geometry::MaterialSource;
use textures::{TextureRefs, TextureStore};
use writer::{GlbMaterial, GlbNode, GlbPrimitive, encode_glb};

/// Outcome of a successful `.glb` export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportReport {
    pub exported_entities: usize,
    pub exported_materials: usize,
    pub exported_textures: usize,
    /// Entities or parts that could not be exported, and texture fallbacks.
    pub warnings: Vec<String>,
}

impl State {
    /// Exports `entity_ids` (figures, merged and sculpted meshes) to `path` as
    /// a `.glb` file. Imported/skinned models in the selection are skipped with
    /// a warning. The file is written atomically and source assets are never
    /// overwritten.
    pub fn export_glb(&self, entity_ids: &[EntityId], path: &Path) -> Result<ExportReport, String> {
        let extract_dir = rai_engine_core::startup_config::extract_dir().map(PathBuf::from);
        export_world_glb(
            &self.world,
            &self.save_registry,
            entity_ids,
            path,
            extract_dir.as_deref(),
        )
    }
}

pub(crate) fn export_world_glb(
    world: &World,
    save_registry: &EntitySaveRegistry,
    entity_ids: &[EntityId],
    path: &Path,
    extract_dir: Option<&Path>,
) -> Result<ExportReport, String> {
    if entity_ids.is_empty() {
        return Err("no entities selected to export".to_string());
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"))
    {
        return Err(format!("export path must end in .glb: {}", path.display()));
    }
    if path.is_dir() {
        return Err(format!("export path is a directory: {}", path.display()));
    }
    refuse_source_asset(path, save_registry, extract_dir)?;

    let scene = geometry::collect_scene(world, save_registry, entity_ids);
    let geometry::CollectedScene {
        entities,
        bounds_min,
        bounds_max,
        mut warnings,
    } = scene;
    if entities.is_empty() {
        return Err("no exportable geometry in the selection".to_string());
    }
    let pivot = Vec3::new(
        (bounds_min.x + bounds_max.x) * 0.5,
        bounds_min.y,
        (bounds_min.z + bounds_max.z) * 0.5,
    );

    let mut texture_store = TextureStore::new();
    let mut materials: Vec<GlbMaterial> = Vec::new();
    let mut material_indices: HashMap<MaterialKey, usize> = HashMap::new();
    let mut nodes = Vec::with_capacity(entities.len());

    for entity in entities {
        let translation = (entity.position - pivot).to_array();
        let rotation = canonical_rotation(entity.rotation);
        let mut primitives = Vec::with_capacity(entity.primitives.len());
        for (part_index, primitive) in entity.primitives.into_iter().enumerate() {
            let refs = primitive
                .material
                .texture_path
                .as_deref()
                .and_then(|raw| texture_store.resolve(raw, extract_dir));
            let (material, key) = resolve_material(&primitive.material, refs.as_ref());
            let material_index = match material_indices.get(&key) {
                Some(&index) => index,
                None => {
                    let index = materials.len();
                    materials.push(GlbMaterial {
                        name: format!("{}_{part_index}", entity.name),
                        ..material
                    });
                    material_indices.insert(key, index);
                    index
                }
            };
            primitives.push(GlbPrimitive {
                positions: primitive.positions,
                normals: primitive.normals,
                uvs: primitive.uvs,
                indices: primitive.indices,
                material: material_index as u32,
            });
        }
        nodes.push(GlbNode {
            name: entity.name,
            translation,
            rotation,
            primitives,
        });
    }

    warnings.extend(std::mem::take(&mut texture_store.warnings));
    let bytes = encode_glb(&nodes, &materials, texture_store.images())?;
    write_atomic(path, &bytes)?;
    Ok(ExportReport {
        exported_entities: nodes.len(),
        exported_materials: materials.len(),
        exported_textures: texture_store.images().len(),
        warnings,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MaterialKey {
    base_color_factor: [u32; 4],
    metallic: u32,
    roughness: u32,
    color_texture: Option<u32>,
    normal_texture: Option<u32>,
    mr_texture: Option<u32>,
    blend: bool,
}

fn resolve_material(
    source: &MaterialSource,
    refs: Option<&TextureRefs>,
) -> (GlbMaterial, MaterialKey) {
    let color = sanitize_color(source.color);
    let color_alpha = figure_glass_alpha(color[3]);
    let pbr = source.pbr;
    let alpha = match pbr {
        Some(pbr) => clamp01(instance_visual_alpha(&pbr) * color_alpha),
        None => clamp01(color_alpha),
    };
    let color_texture = refs.and_then(|refs| refs.color);
    let (normal_texture, mr_texture) = match refs {
        Some(refs) => match (refs.normal, refs.mr) {
            (Some(normal), Some(mr)) => (Some(normal), Some(mr)),
            _ => (None, None),
        },
        None => (None, None),
    };
    let has_maps = normal_texture.is_some() && mr_texture.is_some();
    let mut roughness = match pbr {
        Some(pbr) => clamp01(pbr.roughness),
        None if has_maps => 1.0,
        None => 0.5,
    };
    let mut metallic = match pbr {
        Some(pbr) => clamp01(pbr.metallic),
        None if has_maps => 1.0,
        None => 0.0,
    };
    if figure_is_glass(color_alpha) && pbr.is_none() {
        roughness = GLASS_ROUGHNESS;
        metallic = 0.0;
    }
    let base_color_factor = if color_texture.is_some() {
        [1.0, 1.0, 1.0, alpha]
    } else {
        [
            srgb_to_linear(color[0]),
            srgb_to_linear(color[1]),
            srgb_to_linear(color[2]),
            alpha,
        ]
    };
    let blend = alpha < OPAQUE_ALPHA_THRESHOLD;
    let material = GlbMaterial {
        name: String::new(),
        base_color_factor,
        base_color_texture: color_texture,
        metallic_factor: metallic,
        roughness_factor: roughness,
        metallic_roughness_texture: mr_texture,
        normal_texture,
        normal_scale: 1.0,
        alpha_blend: blend,
    };
    let key = MaterialKey {
        base_color_factor: base_color_factor.map(f32_bits),
        metallic: f32_bits(metallic),
        roughness: f32_bits(roughness),
        color_texture,
        normal_texture,
        mr_texture,
        blend,
    };
    (material, key)
}

fn sanitize_color(color: [f32; 4]) -> [f32; 4] {
    color.map(|component| {
        if component.is_finite() {
            component.clamp(0.0, 1.0)
        } else {
            1.0
        }
    })
}

fn clamp01(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn f32_bits(value: f32) -> u32 {
    if value == 0.0 {
        0.0f32.to_bits()
    } else {
        value.to_bits()
    }
}

/// Matches `srgb_to_linear` in `shaders/raster/forward.frag`: figure colours are
/// stored as sRGB bytes in a 1x1 albedo texture and decoded by the shader.
fn srgb_to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn canonical_rotation(rotation: glam::Quat) -> Option<[f32; 4]> {
    let mut quat = rotation.to_array();
    if quat[3] < 0.0 {
        quat = quat.map(|value| -value);
    }
    if (quat[0].abs() < 1e-6 && quat[1].abs() < 1e-6 && quat[2].abs() < 1e-6)
        || (quat[3] - 1.0).abs() < 1e-6
    {
        None
    } else {
        Some(quat)
    }
}

fn refuse_source_asset(
    path: &Path,
    registry: &EntitySaveRegistry,
    extract_dir: Option<&Path>,
) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let Ok(target) = std::fs::canonicalize(path) else {
        return Ok(());
    };
    let mut sources: Vec<PathBuf> = Vec::new();
    for meta in registry.meta.values() {
        let models = [Some(meta.path.as_str()), meta.visual_model_path.as_deref()];
        for raw in models.into_iter().flatten() {
            if raw.trim().is_empty() || raw.starts_with('[') {
                continue;
            }
            if let Some(found) = textures::resolve_existing_file(raw, extract_dir) {
                sources.push(found);
            }
        }
        if let Some(shape) = &meta.box_shape
            && let Some(raw) = shape.texture_path.as_deref()
            && let Some(found) = textures::resolve_existing_file(raw, extract_dir)
        {
            sources.push(found);
        }
        if let Some(mesh) = &meta.merged_mesh {
            for sub in &mesh.submeshes {
                if let Some(raw) = sub.texture_path.as_deref()
                    && let Some(found) = textures::resolve_existing_file(raw, extract_dir)
                {
                    sources.push(found);
                }
            }
        }
    }
    for source in sources {
        if let Ok(canonical) = std::fs::canonicalize(&source)
            && canonical == target
        {
            return Err(format!(
                "refusing to overwrite source asset: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("invalid export path: {}", path.display()))?;
    let temp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    let result = std::fs::write(&temp, bytes)
        .map_err(|error| format!("cannot write {}: {error}", temp.display()))
        .and_then(|()| {
            std::fs::rename(&temp, path)
                .map_err(|error| format!("cannot replace {}: {error}", path.display()))
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
