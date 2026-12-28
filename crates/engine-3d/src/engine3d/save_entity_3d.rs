//! Export/import helpers — docs/yaml/gameplay/Entities_Model_3D.yaml

use crate::engine3d::config_3d::directional_light::sun_position_from_bounds;
use crate::engine3d::ecs::{Interactable, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::EntitySaveMeta;
use crate::engine3d::ipc::{
    SaveAnimationSnapshot, SaveConfigCameraSnapshot, SaveConfigEditorCameraSnapshot,
    SaveEntity3DSnapshot, SaveScriptSnapshot,
};

pub fn entity_category_for(state: &State, id: u32, meta: &EntitySaveMeta) -> String {
    if state.sun_entity == Some(id) {
        return "sun".to_string();
    }
    if state.ground_entity_id() == Some(id) {
        return "ground".to_string();
    }
    if state.play_character_entity == Some(id) {
        return "player".to_string();
    }
    if state.character_entities.contains(&id) {
        return "character".to_string();
    }
    if let Some(name) = state.entity_display_name(id)
        && let Some(from_name) =
            rai_engine_core::editor_defaults::infer_entity_category_from_numbered_name(&name)
        && matches!(
            from_name,
            "environment" | "character" | "weapon" | "projectile" | "animal" | "creature"
        )
    {
        return from_name.to_string();
    }
    if let Some(cat) = meta.entity_category.as_deref() {
        if matches!(
            cat,
            "environment" | "character" | "weapon" | "projectile" | "animal" | "creature"
        ) {
            return cat.to_string();
        }
        // `object` en meta puede ser genérico; el prefijo del nombre manda si es Environment_* / Object_*.
        if cat == "object" {
            if let Some(name) = state.entity_display_name(id)
                && let Some(from_name) =
                    rai_engine_core::editor_defaults::infer_entity_category_from_numbered_name(
                        &name,
                    )
                && matches!(
                    from_name,
                    "environment" | "character" | "weapon" | "projectile" | "animal" | "creature"
                )
            {
                return from_name.to_string();
            }
            return "object".to_string();
        }
    }
    "object".to_string()
}

pub fn entity_model_for(meta: &EntitySaveMeta) -> String {
    meta.visual_model_path
        .as_ref()
        .filter(|p| !p.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| meta.path.clone())
}

pub fn entity_colision_for(state: &State, id: u32) -> bool {
    state.entity_colision.get(&id).copied().unwrap_or(true)
}

/// A cycling sun is saved where the author put it, not where the cycle is now.
fn saved_position(state: &State, id: u32, t: &Transform) -> [f32; 3] {
    if state.sun_entity == Some(id) && state.sun_cycle_enabled {
        return sun_position_from_bounds(
            &state.world_bounds_3d,
            state.sun_authored_phase,
            state.sun_rise_cardinal,
        )
        .to_array();
    }
    t.position.to_array()
}

/// The player is placed from its feet through its model bounds, which leaves
/// rounding residue that would change the file on every save.
fn settled(position: [f32; 3]) -> [f32; 3] {
    // Adding zero turns -0.0 into 0.0.
    position.map(|v| (v * 1.0e4).round() / 1.0e4 + 0.0)
}

pub fn build_entity_3d_snapshot(
    state: &State,
    id: u32,
    meta: &EntitySaveMeta,
    t: &Transform,
) -> SaveEntity3DSnapshot {
    let physics_type = if state.physics.has_physics(id) {
        Some(state.physics.get_body_type(id).to_string())
    } else {
        None
    };

    let mut animations = {
        let mut list: Vec<SaveAnimationSnapshot> = state
            .animations
            .get(&id)
            .map(|map| {
                map.iter()
                    .map(|(anim_name, anim)| state.animation_to_snapshot(id, anim_name, anim))
                    .collect()
            })
            .unwrap_or_default();
        if list.is_empty()
            && let Some(binding) = state.model_animation_bindings.get(&id)
            && let Some(asset) = state.get_model_asset_for_entity(&binding.asset_path, id)
        {
            let default_name = state.model_clip_defaults.get(&id);
            list = asset
                .clips
                .iter()
                .map(|c| {
                    // A homonym retargeted from a source plays the source clip;
                    // persist its effective fps (source-only clips already use
                    // their own source fps below).
                    let effective_fps = binding
                        .retarget_for_clip(&c.name)
                        .0
                        .and_then(|source| source.clips.iter().find(|sc| sc.name == c.name))
                        .map(|sc| sc.fps.round().max(1.0) as u32)
                        .unwrap_or_else(|| c.fps.round() as u32);
                    SaveAnimationSnapshot {
                        name: c.name.clone(),
                        fps: effective_fps,
                        loop_: true,
                        is_default: default_name
                            .map(|d| d == &c.name)
                            .filter(|&b| b)
                            .map(|_| true),
                        facing_right: None,
                        logical_w: 1,
                        logical_h: 1,
                        audio_path: None,
                        frames: vec![],
                        scripts: vec![],
                        is_cancelable: None,
                        embedded_in_model: Some(true),
                        root_motion: state
                            .root_motion_by_clip
                            .get(&id)
                            .and_then(|by_name| by_name.get(&c.name))
                            .copied()
                            .filter(|&enabled| enabled),
                    }
                })
                .collect();
        }
        if list.is_empty() { None } else { Some(list) }
    };

    // Retarget humanoid persistido: lista acumulada de (clip, fuente
    // durable) más una posible fuente model-wide legacy. Las claves
    // singulares `retarget_source_model_id`/`retarget_clip` se emiten con
    // el último envío (o la fuente model-wide) para compatibilidad con
    // saves de clip único; la lista nueva manda al cargar. Los clips
    // solo-en-origen viajan como entradas embebidas sin frames (igual que
    // los propios del asset) para que la lista de animaciones del destino
    // sobreviva al guardado sin depender de la fuente en el próximo
    // arranque.
    let retarget_state = state.entity_retarget_state(id);
    let retarget_clips: Vec<crate::engine3d::ipc::RetargetClipSource> = retarget_state
        .clips
        .iter()
        .filter(|entry| !entry.clip.trim().is_empty() && !entry.source_model_id.trim().is_empty())
        .cloned()
        .collect();
    let retarget_model_wide = retarget_state
        .model_wide
        .clone()
        .filter(|key| !key.trim().is_empty());
    let (retarget_source_model_id, retarget_clip) = if let Some(last) = retarget_clips.last() {
        (Some(last.source_model_id.clone()), Some(last.clip.clone()))
    } else if let Some(key) = retarget_model_wide.clone() {
        (Some(key), None)
    } else {
        (None, None)
    };
    if let Some(binding) = state.model_animation_bindings.get(&id)
        && let Some(target_asset) = state.get_model_asset_for_entity(&binding.asset_path, id)
    {
        let mut transfers: Vec<(String, Option<String>)> = Vec::new();
        if let Some(key) = retarget_model_wide.as_deref() {
            transfers.push((key.to_string(), None));
        }
        for entry in &retarget_clips {
            transfers.push((entry.source_model_id.clone(), Some(entry.clip.clone())));
        }
        for (source_key, clip_filter) in transfers {
            let Some(source_asset) = state.cached_retarget_source_asset(&source_key) else {
                continue;
            };
            if !crate::engine3d::config_3d::model_animation::can_retarget(
                &source_asset,
                &target_asset,
            ) {
                continue;
            }
            let list = animations.get_or_insert_default();
            for clip in &source_asset.clips {
                if let Some(sent) = clip_filter.as_deref()
                    && sent != clip.name
                {
                    continue;
                }
                if list.iter().any(|own| own.name == clip.name) {
                    continue;
                }
                list.push(SaveAnimationSnapshot {
                    name: clip.name.clone(),
                    fps: clip.fps.round().max(1.0) as u32,
                    loop_: true,
                    is_default: None,
                    facing_right: None,
                    logical_w: 1,
                    logical_h: 1,
                    audio_path: None,
                    frames: vec![],
                    scripts: vec![],
                    is_cancelable: None,
                    embedded_in_model: Some(true),
                    root_motion: state
                        .root_motion_by_clip
                        .get(&id)
                        .and_then(|by_name| by_name.get(&clip.name))
                        .copied()
                        .filter(|&enabled| enabled),
                });
            }
        }
        if animations.as_ref().is_some_and(|list| list.is_empty()) {
            animations = None;
        }
    }

    let scripts = {
        let list: Vec<SaveScriptSnapshot> = state
            .save_registry
            .script_sources
            .get(&id)
            .map(|sources| {
                sources
                    .iter()
                    .map(|s| SaveScriptSnapshot {
                        name: s.name.clone(),
                        source: s.source.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if list.is_empty() { None } else { Some(list) }
    };

    let controls = state.control_bindings_by_entity.get(&id).cloned();
    let category = entity_category_for(state, id, meta);
    let controls = if category == "player" { controls } else { None };

    let model = entity_model_for(meta);
    let model_id = state.imported_model_registry.model_id_for_path(&model);

    let attachment = state.entity_attachments.get(&id);
    let attach_parent_id = attachment.and_then(|a| a.parent_id());
    let (attach_socket_host_id, attach_socket_name) = attachment
        .and_then(|a| match &a.anchor {
            crate::engine3d::config_3d::entity_attachments::AttachmentAnchor::Socket {
                host_entity_id,
                socket_name,
            } => Some((*host_entity_id, Some(socket_name.clone()))),
            _ => None,
        })
        .map(|(host, name)| (Some(host), name))
        .unwrap_or((None, None));
    let attach_local_position = attachment.map(|a| a.local_position.to_array());
    let attach_local_rotation = attachment.map(|a| {
        [
            a.local_rotation.x,
            a.local_rotation.y,
            a.local_rotation.z,
            a.local_rotation.w,
        ]
    });
    let attach_local_scale = attachment.map(|a| a.child_world_scale.to_array());

    let sockets = state
        .entity_sockets
        .get(&id)
        .map(|list| list.iter().map(|s| s.to_snapshot()).collect())
        .unwrap_or_default();

    let bone_physics = state.list_entity_bone_physics(id);

    let projectile = if category == "projectile" {
        Some(state.projectile_config_for(id))
    } else {
        None
    };

    SaveEntity3DSnapshot {
        id,
        name: state
            .entity_display_name(id)
            .unwrap_or_else(|| format!("Entity {id}")),
        category,
        model,
        model_id,
        retarget_source_model_id,
        retarget_clip,
        retarget_clips,
        retarget_model_wide_source_model_id: retarget_model_wide,
        position: saved_position(state, id, t),
        rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
        scale: t.scale.to_array(),
        physics_type,
        colision: entity_colision_for(state, id),
        hardness: state.entity_hardness_for(id),
        animations,
        scripts,
        blueprint_id: state.entity_blueprint_ids.get(&id).cloned(),
        controls,
        texture_lod: None,
        attach_parent_id,
        attach_local_position,
        attach_local_rotation,
        attach_local_scale,
        attach_socket_host_id,
        attach_socket_name,
        sockets,
        bone_physics,
        projectile,
        interactable: state.world.get::<Interactable>(id).cloned(),
        box_shape: meta.box_shape.clone(),
        merged_mesh: meta.merged_mesh.clone(),
        is_npc: state.entity_is_npc_for(id),
        ground_blend: crate::engine3d::config_3d::worldgen::ground_blend::saved_blend_height(
            state.world.get::<crate::engine3d::ecs::GroundBlend>(id),
            state.entity_blueprint_ids.get(&id).map(String::as_str),
        ),
        npc_ai: state.entity_npc_ai_for(id),
    }
}

pub fn build_player_snapshot(state: &State) -> Option<SaveEntity3DSnapshot> {
    let id = state.play_character_entity?;
    let meta = state.resolve_entity_save_meta(id)?;
    let t = state.world.get::<Transform>(id)?;
    let mut snap = build_entity_3d_snapshot(state, id, &meta, t);
    snap.position = settled(state.play_character_feet_position().to_array());
    Some(snap)
}

pub fn build_config_camera_snapshot(state: &State) -> Option<SaveConfigCameraSnapshot> {
    if !state.has_play_character() {
        return None;
    }
    let (yaw, pitch) = if state.uses_editor_viewport_camera() {
        (state.editor_viewport_yaw, state.editor_viewport_pitch)
    } else {
        (state.camera.yaw, state.camera.pitch)
    };
    Some(SaveConfigCameraSnapshot {
        camera_eye_position: Some(state.play_camera_eye_position.to_array()),
        fps_camera_yaw: Some(state.camera.yaw),
        fps_camera_pitch: Some(state.camera.pitch),
        yaw,
        pitch,
        fov_y: state.camera.fov_y,
        frustum_distance: state.fps_editor_frustum_distance,
        camera_clip_radius: Some(state.play_camera_clip_radius),
        camera_follow_mode: state.play_camera_follow_mode,
        camera_view: state.play_camera_view,
        camera_fixed_position: state.play_camera_fixed_position.map(|p| p.to_array()),
        camera_filters: state.camera_filters.sanitized(),
    })
}

pub fn build_config_editor_camera_snapshot(
    state: &State,
) -> Option<SaveConfigEditorCameraSnapshot> {
    let id = state.editor_camera_entity?;
    let t = state.world.get::<Transform>(id)?;
    Some(SaveConfigEditorCameraSnapshot {
        position: t.position.to_array(),
        rotation: Some([t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w]),
    })
}

#[cfg(test)]
mod tests {
    use super::settled;

    #[test]
    fn settled_position_drops_placement_residue() {
        let saved = settled([-2.814_213e-8, 2.614_548e-8, 8.224_538e-6]);
        assert!(saved.iter().all(|v| v.to_bits() == 0.0_f32.to_bits()));
        assert_eq!(settled([1.5, -2.25, 0.5]), [1.5, -2.25, 0.5]);
    }
}
