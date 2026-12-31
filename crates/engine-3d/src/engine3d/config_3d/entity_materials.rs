//! Material reporting and per-entity material edits for figures and merged
//! entities (`set_entity_material`, `entity_list` materials).

use std::sync::Arc;

use rai_engine_core::texture_library;

use crate::engine3d::config_3d::sculpt::SculptState;
use crate::engine3d::engine::{State, UndoAction};
use crate::engine3d::ipc::{
    BoxShapeSnapshot, EngineEvent, EntityMaterial, EntityMaterialSource, send_event,
};
use crate::engine3d::merge::data::{MergedMesh, MergedSubmesh, SculptOrigin, SharedMergedMesh};

/// Cap of materials reported per merged entity; `material_count` keeps the total.
pub(crate) const MAX_LISTED_MATERIALS: usize = 16;

/// Stable display reference of a stored texture path: `library:<id>` for a
/// project copy of a library material, otherwise the project path.
pub(crate) fn texture_reference(path: Option<&str>) -> Option<String> {
    let path = path?.trim();
    if path.is_empty() {
        return None;
    }
    if texture_library::material_for_reference(path).is_some() {
        return Some(path.to_string());
    }
    Some(texture_library::reference_for_path(path).unwrap_or_else(|| path.replace('\\', "/")))
}

fn stored_texture(path: Option<&str>) -> Option<String> {
    path.map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_string)
}

fn texture_material(path: Option<&str>) -> Option<&'static texture_library::Material> {
    let path = path?.trim();
    if path.is_empty() {
        return None;
    }
    texture_library::material_for_reference(path)
        .or_else(|| texture_library::material_for_project_path(path))
}

type MaterialKey = ([u32; 4], Option<String>, [u32; 2]);

fn material_key(color: [f32; 4], texture_path: Option<&str>, repeat: [f32; 2]) -> MaterialKey {
    (
        color.map(f32::to_bits),
        texture_reference(texture_path),
        repeat.map(f32::to_bits),
    )
}

struct MaterialGroup {
    index: u32,
    key: MaterialKey,
    stored_texture: Option<String>,
    color: [f32; 4],
    repeat: [f32; 2],
    submeshes: Vec<usize>,
}

fn material_groups(mesh: &MergedMesh) -> Vec<MaterialGroup> {
    let mut groups: Vec<MaterialGroup> = Vec::new();
    for (sub_index, sub) in mesh.submeshes.iter().enumerate() {
        let stored = stored_texture(sub.texture_path.as_deref());
        let key = material_key(sub.color, stored.as_deref(), sub.texture_repeat);
        if let Some(group) = groups.iter_mut().find(|group| group.key == key) {
            group.submeshes.push(sub_index);
        } else {
            let index = groups.len() as u32;
            groups.push(MaterialGroup {
                index,
                key,
                stored_texture: stored,
                color: sub.color,
                repeat: sub.texture_repeat,
                submeshes: vec![sub_index],
            });
        }
    }
    groups
}

/// Deduplicated, capped material list of a merged mesh and its total count.
pub(crate) fn report_materials(mesh: &MergedMesh) -> (Vec<EntityMaterial>, u32) {
    let groups = material_groups(mesh);
    let total = groups.len() as u32;
    let materials = groups
        .into_iter()
        .take(MAX_LISTED_MATERIALS)
        .map(|group| EntityMaterial {
            index: group.index,
            texture: texture_reference(group.stored_texture.as_deref()),
            color: group.color,
            texture_repeat: group.repeat,
        })
        .collect();
    (materials, total)
}

struct SourceMaterial {
    stored_texture: Option<String>,
    color: [f32; 4],
    repeat: [f32; 2],
    figure_size: Option<[f32; 3]>,
}

struct MaterialRequest {
    texture_path: Option<Option<String>>,
    color: Option<[f32; 4]>,
    texture_repeat: Option<[f32; 2]>,
    material_indices: Option<Vec<u32>>,
    copy_material: Option<EntityMaterialSource>,
}

struct MaterialUpdate {
    texture_path: Option<Option<String>>,
    color: Option<[f32; 4]>,
    texture_repeat: Option<[f32; 2]>,
    material_indices: Option<Vec<u32>>,
    source: Option<SourceMaterial>,
}

fn sanitize_color(color: [f32; 4]) -> Result<[f32; 4], String> {
    if color.iter().any(|value| !value.is_finite()) {
        return Err("color must contain finite numbers".into());
    }
    let mut out = color;
    out[3] = crate::engine3d::mesh::figure_glass_alpha(out[3]);
    Ok(out)
}

fn sanitize_repeat(repeat: [f32; 2]) -> Result<[f32; 2], String> {
    if repeat.iter().any(|value| !value.is_finite()) {
        return Err("texture_repeat must contain finite numbers".into());
    }
    Ok([repeat[0].abs().max(0.01), repeat[1].abs().max(0.01)])
}

fn repeat_matches_default(repeat: [f32; 2], expected: [f32; 2]) -> bool {
    repeat
        .iter()
        .zip(expected.iter())
        .all(|(current, expected)| (*current - *expected).abs() <= 0.011)
}

fn uv_factor(new_repeat: [f32; 2], old_repeat: [f32; 2]) -> [f32; 2] {
    let axis = |new: f32, old: f32| {
        if new.is_finite() && old.is_finite() && old > 1e-6 {
            new / old
        } else {
            1.0
        }
    };
    [
        axis(new_repeat[0], old_repeat[0]),
        axis(new_repeat[1], old_repeat[1]),
    ]
}

fn replace_submesh_material(
    sub: &mut MergedSubmesh,
    texture: Option<String>,
    color: [f32; 4],
    repeat: [f32; 2],
) {
    if repeat != sub.texture_repeat {
        let factor = uv_factor(repeat, sub.texture_repeat);
        for uv in &mut sub.uvs {
            uv[0] *= factor[0];
            uv[1] *= factor[1];
        }
        sub.texture_repeat = repeat;
    }
    sub.texture_path = texture;
    sub.color = color;
}

type Replacement = (MaterialKey, Option<String>, [f32; 4], [f32; 2]);

fn apply_replacements_to_origin(mesh: &mut MergedMesh, replacements: &[Replacement]) {
    let Some(origin) = mesh.origin.as_mut() else {
        return;
    };
    match origin {
        SculptOrigin::Figure(shape) => {
            let key = material_key(
                shape.color,
                shape.texture_path.as_deref(),
                shape.texture_repeat,
            );
            if let Some((_, texture, color, repeat)) =
                replacements.iter().find(|replacement| replacement.0 == key)
            {
                shape.texture_path = texture.clone();
                shape.color = *color;
                shape.texture_repeat = *repeat;
            }
        }
        SculptOrigin::Merged(original) => {
            for sub in &mut original.submeshes {
                let key = material_key(sub.color, sub.texture_path.as_deref(), sub.texture_repeat);
                if let Some((_, texture, color, repeat)) =
                    replacements.iter().find(|replacement| replacement.0 == key)
                {
                    replace_submesh_material(sub, texture.clone(), *color, *repeat);
                }
            }
        }
    }
}

impl State {
    pub(crate) fn apply_set_entity_material(
        &mut self,
        id: u32,
        texture_path: Option<Option<String>>,
        color: Option<[f32; 4]>,
        texture_repeat: Option<[f32; 2]>,
        material_indices: Option<Vec<u32>>,
        copy_material: Option<EntityMaterialSource>,
    ) {
        if let Err(message) = self.try_set_entity_material(
            id,
            MaterialRequest {
                texture_path,
                color,
                texture_repeat,
                material_indices,
                copy_material,
            },
        ) {
            send_event(&EngineEvent::Error { message });
        }
    }

    fn try_set_entity_material(&mut self, id: u32, request: MaterialRequest) -> Result<(), String> {
        if request.texture_path.is_none()
            && request.color.is_none()
            && request.texture_repeat.is_none()
            && request.copy_material.is_none()
        {
            return Err(
                "set_entity_material needs texture_path, color, texture_repeat or copy_material"
                    .into(),
            );
        }
        let color = request.color.map(sanitize_color).transpose()?;
        let texture_repeat = request.texture_repeat.map(sanitize_repeat).transpose()?;
        let source = request
            .copy_material
            .as_ref()
            .map(|source| self.read_source_material(source))
            .transpose()?;
        let (shape, mesh) = self
            .save_registry
            .meta
            .get(&id)
            .map(|meta| (meta.box_shape.clone(), meta.merged_mesh.clone()))
            .ok_or_else(|| format!("Entity {id} not found"))?;
        let update = MaterialUpdate {
            texture_path: request.texture_path,
            color,
            texture_repeat,
            material_indices: request.material_indices,
            source,
        };
        if let Some(mesh) = mesh {
            self.apply_material_to_merged(id, shape, mesh, update)
        } else if let Some(shape) = shape {
            self.apply_material_to_figure(id, shape, update)
        } else {
            Err(format!(
                "Entity {id} is not a figure or merged entity: imported model materials come from the model and cannot be edited"
            ))
        }
    }

    fn read_source_material(
        &self,
        source: &EntityMaterialSource,
    ) -> Result<SourceMaterial, String> {
        let meta = self
            .save_registry
            .meta
            .get(&source.id)
            .ok_or_else(|| format!("Source entity {} not found", source.id))?;
        if let Some(mesh) = &meta.merged_mesh {
            let groups = material_groups(mesh);
            let index = source.material_index.unwrap_or(0);
            let Some(group) = groups.get(index as usize) else {
                return Err(format!(
                    "Source entity {} has no material index {index} (it has {} materials)",
                    source.id,
                    groups.len()
                ));
            };
            return Ok(SourceMaterial {
                stored_texture: group.stored_texture.clone(),
                color: group.color,
                repeat: group.repeat,
                figure_size: None,
            });
        }
        if let Some(shape) = &meta.box_shape {
            if let Some(index) = source.material_index
                && index != 0
            {
                return Err(format!(
                    "Source entity {} has no material index {index} (a figure has 1 material)",
                    source.id
                ));
            }
            return Ok(SourceMaterial {
                stored_texture: stored_texture(shape.texture_path.as_deref()),
                color: shape.color,
                repeat: shape.texture_repeat,
                figure_size: Some([shape.width, shape.height, shape.depth]),
            });
        }
        Err(format!(
            "Source entity {} has no editable material (imported model materials cannot be copied)",
            source.id
        ))
    }

    fn apply_material_to_figure(
        &mut self,
        id: u32,
        shape: BoxShapeSnapshot,
        update: MaterialUpdate,
    ) -> Result<(), String> {
        if let Some(indices) = &update.material_indices {
            if indices.is_empty() {
                return Err("material_indices must not be empty".into());
            }
            if indices.iter().any(|&index| index != 0) {
                return Err(format!(
                    "Material index out of range: figure {id} has 1 material (index 0)"
                ));
            }
        }
        let previous = shape.clone();
        let target_size = [shape.width, shape.height, shape.depth];
        let mut stored = stored_texture(shape.texture_path.as_deref());
        let mut new_color = shape.color;
        let mut new_repeat = shape.texture_repeat;
        let old_library = texture_material(stored.as_deref());
        let mut repeat_is_default = new_repeat == [1.0, 1.0]
            || old_library.is_some_and(|material| {
                repeat_matches_default(
                    new_repeat,
                    texture_library::default_repeat(
                        &shape.shape,
                        target_size,
                        material.tile_meters,
                    ),
                )
            });
        if let Some(source) = &update.source {
            stored = match &source.stored_texture {
                Some(raw) => self.resolve_material_texture_reference(raw)?,
                None => None,
            };
            new_color = source.color;
            new_repeat = if let Some(material) = texture_material(stored.as_deref()) {
                repeat_is_default = true;
                texture_library::default_repeat(&shape.shape, target_size, material.tile_meters)
            } else {
                repeat_is_default = false;
                if let Some(old_size) = source.figure_size {
                    texture_library::resize_repeat(
                        &shape.shape,
                        source.repeat,
                        old_size,
                        target_size,
                    )
                } else {
                    source.repeat
                }
            };
        }
        if let Some(explicit) = &update.texture_path {
            stored = match explicit {
                None => None,
                Some(raw) => self.resolve_material_texture_reference(raw)?,
            };
            if let Some(material) = texture_material(stored.as_deref())
                && (repeat_is_default || update.source.is_some())
            {
                new_repeat = texture_library::default_repeat(
                    &shape.shape,
                    target_size,
                    material.tile_meters,
                );
            }
        }
        if let Some(color) = update.color {
            new_color = color;
        }
        if let Some(repeat) = update.texture_repeat {
            new_repeat = repeat;
        }
        let next = BoxShapeSnapshot {
            texture_path: stored,
            color: new_color,
            texture_repeat: new_repeat,
            ..shape
        };
        if next == previous {
            return Ok(());
        }
        let Some((_, before_scale)) = self.capture_box_shape_undo_snapshot(id) else {
            return Ok(());
        };
        if !self.is_applying_undo {
            self.redo_stack.clear();
            self.undo_stack.push(UndoAction::RestoreBoxShape {
                id,
                before: previous,
                before_scale,
            });
            self.sync_editor_scenes_undo_dirty_to_renderer();
        }
        self.apply_box_shape_snapshot(id, next, before_scale, true);
        Ok(())
    }

    fn apply_material_to_merged(
        &mut self,
        id: u32,
        box_shape: Option<BoxShapeSnapshot>,
        old_mesh: SharedMergedMesh,
        update: MaterialUpdate,
    ) -> Result<(), String> {
        let mut mesh = (*old_mesh).clone();
        let groups = material_groups(&mesh);
        if groups.is_empty() {
            return Err(format!("Entity {id} has no materials"));
        }
        let selected: Vec<usize> = match &update.material_indices {
            Some(list) => {
                if list.is_empty() {
                    return Err("material_indices must not be empty".into());
                }
                let mut selected = Vec::new();
                for &index in list {
                    if index as usize >= groups.len() {
                        return Err(format!(
                            "Material index {index} out of range: entity {id} has {} materials",
                            groups.len()
                        ));
                    }
                    if !selected.contains(&(index as usize)) {
                        selected.push(index as usize);
                    }
                }
                selected
            }
            None => (0..groups.len()).collect(),
        };
        let mut replacements: Vec<Replacement> = Vec::new();
        for group in &groups {
            if !selected.contains(&(group.index as usize)) {
                continue;
            }
            let mut stored = group.stored_texture.clone();
            let mut new_color = group.color;
            let mut new_repeat = group.repeat;
            if let Some(source) = &update.source {
                stored = match &source.stored_texture {
                    Some(raw) => self.resolve_material_texture_reference(raw)?,
                    None => None,
                };
                new_color = source.color;
                new_repeat = source.repeat;
            }
            if let Some(explicit) = &update.texture_path {
                stored = match explicit {
                    None => None,
                    Some(raw) => self.resolve_material_texture_reference(raw)?,
                };
            }
            if let Some(color) = update.color {
                new_color = color;
            }
            if let Some(repeat) = update.texture_repeat {
                new_repeat = repeat;
            }
            replacements.push((group.key.clone(), stored.clone(), new_color, new_repeat));
            for &sub_index in &group.submeshes {
                let sub = &mut mesh.submeshes[sub_index];
                replace_submesh_material(sub, stored.clone(), new_color, new_repeat);
            }
        }
        apply_replacements_to_origin(&mut mesh, &replacements);
        if mesh == *old_mesh {
            return Ok(());
        }
        mesh.validate()?;
        let before = SculptState {
            box_shape,
            mesh: Some(old_mesh),
        };
        let Some(meta) = self.save_registry.meta.get_mut(&id) else {
            return Err(format!("Entity {id} not found"));
        };
        meta.merged_mesh = Some(Arc::new(mesh.clone()));
        self.upload_sculpt_geometry(id, &mesh, false);
        if !self.is_applying_undo {
            self.redo_stack.clear();
            self.undo_stack.push(UndoAction::RestoreMaterial {
                id,
                state: Box::new(before),
            });
            self.sync_editor_scenes_undo_dirty_to_renderer();
        }
        if self.selected_entity == Some(id) {
            self.send_entity_selected_event(id);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "entity_materials_tests.rs"]
mod tests;
