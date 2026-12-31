//! Instance attributes of one drawn entity: the single place they are built,
//! for the per-frame batching and for the retained static cache.

use super::*;
use crate::engine3d::config_3d::mesh_impostor::IMPOSTOR_ALPHA_CUTOFF;
use crate::engine3d::config_3d::model_lod::BILLBOARD_LEVEL;
use crate::engine3d::ecs::{
    ComponentStorage, GroundBlend, NameComponent, StaticModelParts, Transform,
};
use crate::engine3d::mesh::InstanceData;
use crate::engine3d::probe_registry::{ProbeField, select_probe_slot};
use crate::engine3d::texture::AlbedoArray;

/// One instance and what its batch is keyed by.
#[derive(Clone, Copy)]
pub(crate) struct BuiltInstance {
    pub mesh_idx: usize,
    pub layer: u32,
    pub probe_layer: i32,
    pub albedo: AlbedoArray,
    pub inst: InstanceData,
}

/// Component storages resolved once for a pass over many entities.
pub(crate) struct InstanceSource<'a> {
    state: &'a State,
    parts: Option<&'a ComponentStorage<StaticModelParts>>,
    names: Option<&'a ComponentStorage<NameComponent>>,
    pbr: Option<&'a ComponentStorage<SurfacePbr>>,
    blends: Option<&'a ComponentStorage<GroundBlend>>,
    transforms: Option<&'a ComponentStorage<Transform>>,
}

fn probe_layer_at(probe_fields: &[ProbeField], model: &Mat4) -> i32 {
    select_probe_slot(probe_fields, model.transform_point3(GlamVec3::ZERO))
        .map(|slot| slot as i32)
        .unwrap_or(-1)
}

impl<'a> InstanceSource<'a> {
    pub fn new(state: &'a State) -> Self {
        Self {
            state,
            parts: state.world.storage::<StaticModelParts>(),
            names: state.world.storage::<NameComponent>(),
            pbr: state.world.storage::<SurfacePbr>(),
            blends: state.world.storage::<GroundBlend>(),
            transforms: state.world.storage::<Transform>(),
        }
    }

    fn selection_flag(&self, entity_id: crate::engine3d::ecs::EntityId) -> f32 {
        let state = self.state;
        let is_selected = state.selected_entity == Some(entity_id)
            || state.selected_entities.contains(&entity_id);
        let is_hovered = !state.suppress_mouse_hover && state.hovered_entity == Some(entity_id);
        state.editor_selection_flag(entity_id, is_selected, is_hovered)
    }

    /// The `MeshComponent` of the entry, `None` when it is not drawn here.
    pub fn primary(
        &self,
        entry: &SceneEntry,
        probe_fields: &[ProbeField],
    ) -> Option<BuiltInstance> {
        let (entity_id, mesh_idx, tex_idx, model_matrix, level, fade) = entry;
        let state = self.state;
        if state.is_quick_build_ghost(*entity_id) || state.plane_tool_ghost_id == Some(*entity_id) {
            return None;
        }
        if state.preview_playing
            && !state.debug_mode
            && (state.collider_entities.contains(entity_id)
                || state.execution_area_entities.contains(entity_id))
        {
            return None;
        }
        let flag = self.selection_flag(*entity_id);
        let layer = state.texture_layer_for(*tex_idx);
        let albedo = state.albedo_array_for(*tex_idx);
        let mut inst = InstanceData::new(*model_matrix, flag, layer);
        let meta = state.save_registry.meta.get(entity_id);
        let is_figure =
            meta.is_some_and(|meta| meta.box_shape.is_some() || meta.merged_mesh.is_some());
        let is_terrain = self
            .names
            .and_then(|storage| storage.get(*entity_id))
            .is_some_and(|name| name.name == "TerrainChunk");
        let billboard = *level == BILLBOARD_LEVEL as i32;
        let mut has_parts = false;
        let mut part_alpha = 1.0;
        let mut part0_tex_idx = 0usize;
        if billboard {
            crate::engine3d::mesh::apply_alpha_params(&mut inst, 1, IMPOSTOR_ALPHA_CUTOFF);
            if let Some(normal_tex) = state.billboard_normal_tex(*tex_idx) {
                inst.material_maps[3] = tex_layer_f32(state, normal_tex);
            }
        } else if let Some(parts) = self.parts.and_then(|storage| storage.get(*entity_id))
            && let Some(part0) = parts.parts.first()
        {
            has_parts = true;
            part0_tex_idx = part0.tex_idx;
            part_alpha = part0.base_color_factor[3];
            inst.base_color_factor = part0.base_color_factor;
            inst.base_color_factor[3] = 1.0;
            inst.emissive_factor = [
                part0.emissive_factor[0],
                part0.emissive_factor[1],
                part0.emissive_factor[2],
                part0.normal_scale,
            ];
            apply_material_maps(state, &mut inst, part0);
            crate::engine3d::mesh::apply_alpha_params(
                &mut inst,
                part0.alpha_mode,
                part0.alpha_cutoff,
            );
        }
        let mut has_pbr = false;
        if let Some(pbr) = self.pbr.and_then(|storage| storage.get(*entity_id)) {
            has_pbr = true;
            // `tex_layer_pad.w` es IOR en modelos y la capa Grass en terreno. El IOR
            // del terreno es 0 y coincidiría con el checker (capa 0).
            if is_terrain {
                inst.flag_pad[3] = pbr.roughness;
                inst.tex_layer_pad[1] = pbr.metallic;
                inst.flag_pad[1] =
                    crate::engine3d::config_3d::pbr_presets::instance_visual_alpha(pbr);
            } else {
                apply_surface_pbr_to_instance(&mut inst, pbr);
            }
        }
        apply_figure_maps(state, &mut inst, *tex_idx);
        if has_parts {
            if is_figure {
                if !state.figure_tex_uses_flat_color(part0_tex_idx) {
                    inst.base_color_factor[0] = 1.0;
                    inst.base_color_factor[1] = 1.0;
                    inst.base_color_factor[2] = 1.0;
                }
                apply_figure_glass(&mut inst, part_alpha, has_pbr);
            } else if part_alpha < 1.0 {
                inst.flag_pad[1] *= part_alpha.clamp(0.0, 1.0);
            }
        } else if let Some(shape) = meta.and_then(|meta| meta.box_shape.as_ref()) {
            if state.figure_tex_uses_flat_color(*tex_idx) {
                crate::engine3d::mesh::set_figure_flat_base_color(
                    &mut inst,
                    [shape.color[0], shape.color[1], shape.color[2]],
                );
            }
            apply_figure_glass(&mut inst, shape.color[3], has_pbr);
        }
        apply_ground_blend(state, &mut inst, *entity_id, self.blends, self.transforms);
        inst.alpha_params[3] = *fade;
        // Ranura de sonda de la entidad: la más cercana cuyo volumen la contiene (`-1` = ninguna →
        // el shader cae al cielo procedural). Se resuelve por entidad y entra en la clave de lote,
        // así dos entidades con la misma malla pero distinta sonda no comparten instancing.
        let probe_layer = probe_layer_at(probe_fields, model_matrix);
        inst.tex_layer_pad[2] = probe_layer as f32;
        let is_plane_wall =
            meta.is_some_and(crate::engine3d::config_3d::plane_tools::is_plane_wall_meta);
        if is_plane_wall {
            inst.flag_pad[1] = crate::engine3d::config_3d::plane_tools::PLANE_WALL_VISUAL_ALPHA;
            inst.flag_pad[2] = crate::engine3d::config_3d::plane_tools::PLANE_WALL_RENDER_KIND;
        }
        if (state.water.entity().is_some() || !state.water.mass.is_empty())
            && state.water.is_surface(*entity_id)
        {
            inst.flag_pad[2] = crate::engine3d::mesh::RENDER_KIND_WATER;
        }
        if is_terrain && let Some(base) = state.worldgen.material_base {
            inst.flag_pad[2] = crate::engine3d::mesh::RENDER_KIND_TERRAIN;
            inst.tex_layer_pad[3] = base as f32;
            if let Some(&(tile, forest_tile)) = state.worldgen.entity_splat_tile.get(entity_id) {
                inst.tex_layer_pad[1] = tile as f32;
                inst.tex_layer_pad[2] = forest_tile as f32;
            }
        }
        Some(BuiltInstance {
            mesh_idx: *mesh_idx,
            layer,
            probe_layer,
            albedo,
            inst,
        })
    }

    /// Parts 1..N of a multipart static model, drawn with the entity transform.
    /// A billboard replaces them all.
    pub fn parts(
        &self,
        entry: &SceneEntry,
        probe_fields: &[ProbeField],
        mut emit: impl FnMut(BuiltInstance),
    ) {
        let (entity_id, _, _, model_matrix, level, fade) = entry;
        let state = self.state;
        if *level == BILLBOARD_LEVEL as i32 {
            return;
        }
        let Some(model_parts) = self.parts.and_then(|storage| storage.get(*entity_id)) else {
            return;
        };
        if model_parts.parts.len() <= 1 || state.model_animation_bindings.contains_key(entity_id) {
            return;
        }
        let flag = self.selection_flag(*entity_id);
        let probe_layer = probe_layer_at(probe_fields, model_matrix);
        let is_figure = state
            .save_registry
            .meta
            .get(entity_id)
            .is_some_and(|meta| meta.box_shape.is_some() || meta.merged_mesh.is_some());

        for part in model_parts.parts.iter().skip(1) {
            let layer = state.texture_layer_for(part.tex_idx);
            let albedo = state.albedo_array_for(part.tex_idx);
            let mut inst = InstanceData::new(*model_matrix, flag, layer);
            if part.roughness >= 0.0 {
                inst.flag_pad[3] = part.roughness;
                inst.tex_layer_pad[1] = part.metallic;
                inst.tex_layer_pad[3] = part.ior;
            }
            let part_alpha = part.base_color_factor[3];
            inst.base_color_factor = part.base_color_factor;
            inst.base_color_factor[3] = 1.0;
            inst.emissive_factor = [
                part.emissive_factor[0],
                part.emissive_factor[1],
                part.emissive_factor[2],
                part.normal_scale,
            ];
            apply_material_maps(state, &mut inst, part);
            crate::engine3d::mesh::apply_alpha_params(
                &mut inst,
                part.alpha_mode,
                part.alpha_cutoff,
            );
            apply_figure_maps(state, &mut inst, part.tex_idx);
            if is_figure {
                if !state.figure_tex_uses_flat_color(part.tex_idx) {
                    inst.base_color_factor[0] = 1.0;
                    inst.base_color_factor[1] = 1.0;
                    inst.base_color_factor[2] = 1.0;
                }
                apply_figure_glass(&mut inst, part_alpha, false);
            } else if part_alpha < 1.0 {
                inst.flag_pad[1] *= part_alpha.clamp(0.0, 1.0);
            }
            apply_ground_blend(state, &mut inst, *entity_id, self.blends, self.transforms);
            inst.alpha_params[3] = *fade;
            inst.tex_layer_pad[2] = probe_layer as f32;
            let mesh_idx = state
                .lod_mesh_idx_for(part.mesh_idx, *level as usize)
                .unwrap_or(part.mesh_idx);
            emit(BuiltInstance {
                mesh_idx,
                layer,
                probe_layer,
                albedo,
                inst,
            });
        }
    }
}
