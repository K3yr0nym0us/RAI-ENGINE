use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::engine3d::ecs::EntityId;
use crate::engine3d::engine::State;

#[derive(Debug, Clone)]
pub struct MaterialTexturesCatalog {
    pub material_index: u32,
    #[allow(dead_code)]
    pub material_name: String,
    pub default_image_index: Option<u32>,
    pub variants: Vec<(u32, u32, u32)>,
}

fn build_material_variants(
    indices: &HashSet<u32>,
    all_variants: &[(u32, u32, u32)],
) -> Vec<(u32, u32, u32)> {
    let mut by_size: HashMap<(u32, u32), (u32, u32, u32)> = HashMap::new();
    for &(idx, w, h) in all_variants {
        if indices.contains(&idx) {
            by_size.entry((w, h)).or_insert((idx, w, h));
        }
    }
    let mut out: Vec<_> = by_size.into_values().collect();
    out.sort_by_key(|(_, w, h)| w * h);
    out
}

pub fn catalog_gltf_embedded_textures(path: &Path) -> Result<Vec<MaterialTexturesCatalog>, String> {
    if !crate::engine3d::config_3d::is_gltf_model_path(path.to_string_lossy().as_ref()) {
        return Err("Solo modelos GLB/GLTF".to_string());
    }
    let gltf = gltf::Gltf::open(path).map_err(|e| format!("gltf error: {e}"))?;
    let doc = gltf.document;
    let buffers = gltf::import_buffers(&doc, path.parent(), gltf.blob)
        .map_err(|e| format!("buffers: {e}"))?;

    let mut all_variants: Vec<(u32, u32, u32)> = Vec::new();
    for image in doc.images() {
        let idx = image.index() as u32;
        if let Some((w, h)) =
            crate::engine3d::config_3d::gltf_texture_load::peek_gltf_image_dimensions(
                image,
                &buffers,
                path.parent(),
            )
        {
            all_variants.push((idx, w, h));
        }
    }
    all_variants.sort_by_key(|(_, w, h)| w * h);
    let mut all_by_image_index = all_variants.clone();
    all_by_image_index.sort_by_key(|(idx, _, _)| *idx);

    let mut image_labels: HashMap<u32, String> = HashMap::new();
    for image in doc.images() {
        image_labels.insert(
            image.index() as u32,
            crate::engine3d::config_3d::gltf_texture_load::gltf_image_search_label(image),
        );
    }

    let mut materials = Vec::new();
    for (mat_idx, mat) in doc.materials().enumerate() {
        let default_image_index = mat
            .pbr_metallic_roughness()
            .base_color_texture()
            .map(|info| info.texture().source().index() as u32);
        let name = mat
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Material {}", mat_idx));
        let indices =
            crate::engine3d::config_3d::gltf_texture_load::discover_material_image_indices(
                &doc,
                mat_idx,
                &name,
                &image_labels,
                &all_variants,
                &all_by_image_index,
            );
        let variants = build_material_variants(&indices, &all_variants);
        materials.push(MaterialTexturesCatalog {
            material_index: mat_idx as u32,
            material_name: name,
            default_image_index,
            variants,
        });
    }

    if materials.is_empty() && !all_variants.is_empty() {
        materials.push(MaterialTexturesCatalog {
            material_index: 0,
            material_name: "Default".to_string(),
            default_image_index: all_variants.first().map(|(i, _, _)| *i),
            variants: all_variants,
        });
    }

    Ok(materials)
}

pub fn bootstrap_entity_model_textures(state: &mut State, entity_id: EntityId, _model_path: &str) {
    state.refresh_entity_textures_with_distance(entity_id);
}
