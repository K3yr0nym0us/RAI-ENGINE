use super::paths::*;
use super::*;

pub fn pick_active_save_view(project: &ProjectSaveData) -> Result<ActiveSaveView, String> {
    let active = project
        .activeSceneId
        .and_then(|id| project.scenes.iter().find(|s| s.id == id))
        .or_else(|| project.scenes.first())
        .ok_or_else(|| "escenas vacías en manifest".to_string())?;
    Ok(ActiveSaveView {
        world: active.world.clone(),
        entities: active.entities.clone(),
        player: active.player.clone(),
        config_camera: active.config_camera.clone(),
        config_editor_camera: active.config_editor_camera.clone(),
        sceneId: active.id,
        sceneName: active.name.clone(),
    })
}

pub fn needs_scene_burst_load(_game_style: &str, view: &ActiveSaveView) -> bool {
    !view.entities.is_empty() || view.player.is_some()
}

pub fn find_blueprint<'a>(
    id: &str,
    blueprints: &'a [SavedBlueprint],
) -> Option<&'a SavedBlueprint> {
    blueprints.iter().find(|bp| bp.id == id)
}

pub fn map_control_bindings(
    bindings: Option<&SavedControlBindings>,
) -> Option<ControlBindingsData> {
    bindings.map(|b| ControlBindingsData {
        keyboard_mouse: b
            .keyboard_mouse
            .iter()
            .map(|(k, s)| {
                (
                    k.clone(),
                    ControlScriptData {
                        name: s.name.clone(),
                        source: s.source.clone(),
                    },
                )
            })
            .collect(),
        gamepad: b
            .gamepad
            .iter()
            .map(|(k, s)| {
                (
                    k.clone(),
                    ControlScriptData {
                        name: s.name.clone(),
                        source: s.source.clone(),
                    },
                )
            })
            .collect(),
    })
}

pub fn resolve_saved_entity_transform(entity: &SavedEntity3D) -> EntityRestoreTransform {
    EntityRestoreTransform {
        position: entity.position,
        rotation: entity.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
        scale: entity.scale,
    }
}

/// Herencia de blueprint: model/physics/scripts/animations/colision; transform solo de la instancia.
pub fn build_generic_pending_restore(
    entity: &SavedEntity3D,
    transform: EntityRestoreTransform,
    blueprints: &[SavedBlueprint],
) -> PendingRestore {
    let bp = entity
        .blueprint_id
        .as_deref()
        .and_then(|id| find_blueprint(id, blueprints));
    let physics_type = bp
        .and_then(|b| b.physics_type.clone())
        .or_else(|| entity.physics_type.clone())
        .unwrap_or_else(|| "static".to_string());
    let visual = {
        let marker_model = bp
            .map(|b| b.model.as_str())
            .unwrap_or(entity.model.as_str());
        let marker_model_id = bp
            .and_then(|b| b.model_id.as_deref())
            .filter(|s| !s.is_empty());
        if entity_path_marker(marker_model).is_some() || marker_model == "[Player]" {
            None
        } else if let Some(id) = entity.model_id.as_ref().filter(|s| !s.is_empty()) {
            Some(id.clone())
        } else if let Some(id) = marker_model_id {
            Some(id.to_string())
        } else if is_imported_model_id(&entity.model) {
            Some(entity.model.clone())
        } else {
            Some(marker_model.to_string())
        }
    };
    PendingRestore {
        transform,
        name: Some(entity.name.clone()),
        physics_enabled: bp
            .and_then(|b| b.physics_type.as_ref())
            .or(entity.physics_type.as_ref())
            .is_some(),
        physics_type,
        colision: bp.map(|b| b.colision).unwrap_or(entity.colision),
        hardness: entity.hardness,
        is_npc: entity.is_npc,
        ground_blend: entity.ground_blend,
        npc_ai: entity.npc_ai,
        animations: bp
            .and_then(|b| b.animations.clone())
            .or_else(|| entity.animations.clone()),
        scripts: bp
            .and_then(|b| b.scripts.clone())
            .or_else(|| entity.scripts.clone()),
        control_bindings: map_control_bindings(entity.controls.as_ref()),
        blueprint_id: entity.blueprint_id.clone(),
        entity_category: entity_library_category(&entity.category),
        retarget_source_model_id: entity.retarget_source_model_id.clone(),
        retarget_clip: entity.retarget_clip.clone(),
        retarget_clips: entity.retarget_clips.clone(),
        retarget_model_wide_source_model_id: entity.retarget_model_wide_source_model_id.clone(),
        visual_model_path: visual,
        interactable: entity.interactable.clone(),
        saved_entity_id: entity.id,
    }
}

pub fn build_player_pending_restore_from_entity(entity: &SavedEntity3D) -> PendingRestore {
    let visual = if entity_path_marker(&entity.model).is_some() || entity.model == "[Player]" {
        None
    } else if let Some(id) = entity.model_id.as_ref().filter(|s| !s.is_empty()) {
        Some(id.clone())
    } else if !entity.model.is_empty() {
        Some(entity.model.clone())
    } else {
        None
    };
    PendingRestore {
        transform: EntityRestoreTransform {
            position: entity.position,
            rotation: entity.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
            scale: entity.scale,
        },
        name: Some(entity.name.clone()),
        physics_enabled: entity.physics_type.is_some(),
        physics_type: entity
            .physics_type
            .clone()
            .unwrap_or_else(|| "dynamic".to_string()),
        colision: entity.colision,
        hardness: entity.hardness,
        is_npc: entity.is_npc,
        ground_blend: entity.ground_blend,
        npc_ai: entity.npc_ai,
        animations: entity.animations.clone(),
        scripts: entity.scripts.clone(),
        control_bindings: map_control_bindings(entity.controls.as_ref()),
        blueprint_id: entity.blueprint_id.clone(),
        entity_category: None,
        retarget_source_model_id: entity.retarget_source_model_id.clone(),
        retarget_clip: entity.retarget_clip.clone(),
        retarget_clips: entity.retarget_clips.clone(),
        retarget_model_wide_source_model_id: entity.retarget_model_wide_source_model_id.clone(),
        visual_model_path: visual,
        interactable: entity.interactable.clone(),
        saved_entity_id: entity.id,
    }
}

pub fn apply_entity_scripts(state: &mut State, id: u32, scripts: Option<&[SavedScript]>) {
    let Some(list) = scripts else { return };
    for script in list {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadScript {
            id,
            path: script.name.clone(),
            source: script.source.clone(),
        }));
    }
}

pub fn apply_entity_animations(state: &mut State, id: u32, animations: Option<&[SavedAnimation]>) {
    let Some(list) = animations else { return };
    for anim in list {
        // Registering a model clip as a sprite animation would shadow the
        // model's own list and rewrite it on the next save.
        if anim.embedded_in_model == Some(true) {
            if anim.is_default == Some(true) {
                state.model_clip_defaults.insert(id, anim.name.clone());
            }
            if anim.root_motion == Some(true) {
                state.handle_command(EngineCommand::Only3d(
                    EngineCommand3dOnly::SetAnimationRootMotion {
                        id,
                        name: anim.name.clone(),
                        enabled: true,
                    },
                ));
            }
            continue;
        }
        let frames: Vec<AnimationFrameData> = anim
            .frames
            .iter()
            .map(|f| AnimationFrameData {
                path: f.path.clone(),
                pivot_x: Some(f.pivot_x),
                pivot_y: Some(f.pivot_y),
                src_x: f.src_x,
                src_y: f.src_y,
                src_w: f.src_w,
                src_h: f.src_h,
            })
            .collect();
        let anim_scripts: Vec<AnimScriptData> = anim
            .scripts
            .as_ref()
            .map(|scripts| {
                scripts
                    .iter()
                    .map(|s| AnimScriptData {
                        name: s.name.clone(),
                        source: s.source.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        state.handle_command(EngineCommand::Common(EngineCommandCommon::SetAnimation {
            id,
            name: anim.name.clone(),
            frames,
            fps: anim.fps,
            loop_: anim.r#loop,
            flip_horizontal: !(anim.facing_right.unwrap_or(true)),
            audio_path: anim.audio_path.clone(),
            logical_w: Some(anim.logical_w),
            logical_h: Some(anim.logical_h),
            scripts: anim_scripts,
            is_cancelable: anim.is_cancelable.unwrap_or(true),
            root_motion: anim.root_motion.unwrap_or(false),
        }));
        if anim.is_default.unwrap_or(false) {
            state.handle_command(EngineCommand::Common(
                EngineCommandCommon::SetDefaultAnimation {
                    id,
                    name: anim.name.clone(),
                },
            ));
        }
    }
}

pub fn apply_full_entity_restore(
    state: &mut State,
    id: u32,
    pending: &PendingRestore,
    model_path: &str,
    skip_transform: bool,
    omit_scale: bool,
) {
    let physics = if pending.physics_enabled {
        Some(EntityRestorePhysics {
            enabled: true,
            body_type: pending.physics_type.clone(),
        })
    } else {
        None
    };
    state.apply_entity_restore_inner(
        id,
        pending.name.clone(),
        &pending.transform,
        physics.as_ref(),
        pending.control_bindings.as_ref(),
        omit_scale,
        skip_transform,
    );

    apply_entity_scripts(state, id, pending.scripts.as_deref());
    apply_entity_animations(state, id, pending.animations.as_deref());
    // Fuente de retarget persistida: se registra antes del posible re-bind
    // por `replace_entity_model` para que el binding nuevo la recoja; si la
    // fuente aún no resolvió, el tick la completa cuando cargue.
    state.apply_retarget_source_from_restore(
        id,
        pending.retarget_source_model_id.as_deref(),
        pending.retarget_clip.as_deref(),
        &pending.retarget_clips,
        pending.retarget_model_wide_source_model_id.as_deref(),
    );

    if let Some(visual) = pending
        .visual_model_path
        .as_ref()
        .filter(|p| !p.is_empty() && !models_refer_to_same_asset(state, p, model_path))
    {
        state.replace_entity_model(id, visual);
    }

    // `replace_entity_model` reenlaza el skin y limpia el mapa de root motion.
    // Re-registramos los flags después, sin reintroducir animaciones sprite.
    if let Some(animations) = pending.animations.as_deref() {
        for anim in animations.iter().filter(|a| a.root_motion.unwrap_or(false)) {
            state.handle_command(EngineCommand::Only3d(
                EngineCommand3dOnly::SetAnimationRootMotion {
                    id,
                    name: anim.name.clone(),
                    enabled: true,
                },
            ));
        }
    }

    state.entity_colision.insert(id, pending.colision);
    state.entity_hardness.insert(id, pending.hardness);
    state.set_entity_npc(id, pending.is_npc);
    let ground_blend = state
        .worldgen
        .blend_settings
        .resolve(pending.ground_blend, pending.blueprint_id.as_deref());
    state.set_entity_ground_blend(id, ground_blend);
    if let Some(config) = pending.npc_ai.filter(|_| pending.is_npc) {
        state.set_npc_ai(id, config);
    }
    if let Some(interactable) = pending.interactable.clone() {
        state.world.insert(id, interactable);
    }
    state.reconcile_entity_physics_with_mesh(id);
}

pub fn collect_saved_entity_attachments(
    view: &ActiveSaveView,
) -> Vec<crate::engine3d::config_3d::entity_attachments::SavedEntityAttachment> {
    let mut out = Vec::new();
    let mut push = |entity: &SavedEntity3D| {
        let is_socket = entity.attach_socket_host_id.is_some()
            && entity
                .attach_socket_name
                .as_ref()
                .is_some_and(|n| !n.trim().is_empty());
        let is_entity = entity.attach_parent_id.is_some();

        if !is_socket && !is_entity {
            return;
        }

        let (Some(local_position), Some(local_rotation), Some(child_world_scale)) = (
            entity.attach_local_position,
            entity.attach_local_rotation,
            entity.attach_local_scale,
        ) else {
            return;
        };

        out.push(
            crate::engine3d::config_3d::entity_attachments::SavedEntityAttachment {
                entity_id: entity.id,
                parent_id: if is_socket {
                    None
                } else {
                    entity.attach_parent_id
                },
                attach_socket_host_id: if is_socket {
                    entity.attach_socket_host_id
                } else {
                    None
                },
                attach_socket_name: if is_socket {
                    entity.attach_socket_name.clone()
                } else {
                    None
                },
                local_position,
                local_rotation,
                child_world_scale,
            },
        );
    };
    for entity in &view.entities {
        push(entity);
    }
    if let Some(player) = &view.player {
        push(player);
    }
    out
}

pub fn restore_entity_sockets_after_scene_load(state: &mut State, view: &ActiveSaveView) {
    let mut restore = |entity: &SavedEntity3D| {
        if !entity.sockets.is_empty() {
            state.restore_entity_sockets_from_saved(entity.id, &entity.sockets);
            state.emit_entity_sockets_if_any(entity.id);
        }
    };
    for entity in &view.entities {
        restore(entity);
    }
    if let Some(player) = &view.player {
        restore(player);
    }
}

pub fn restore_entity_bone_physics_after_scene_load(state: &mut State, view: &ActiveSaveView) {
    let mut restore = |entity: &SavedEntity3D| {
        if !entity.bone_physics.is_empty() {
            state.restore_entity_bone_physics_from_saved(entity.id, &entity.bone_physics);
            state.emit_entity_bone_physics_if_any(entity.id);
        }
    };
    for entity in &view.entities {
        restore(entity);
    }
    if let Some(player) = &view.player {
        restore(player);
    }
}

pub fn restore_entity_projectile_config_after_scene_load(state: &mut State, view: &ActiveSaveView) {
    let mut restore = |entity: &SavedEntity3D| {
        if entity.category == "projectile" {
            let config = entity.projectile.clone().unwrap_or_default();
            state.restore_projectile_config_from_saved(entity.id, &config);
            state.emit_projectile_config_changed(entity.id);
        }
    };
    for entity in &view.entities {
        restore(entity);
    }
    if let Some(player) = &view.player {
        restore(player);
    }
}

pub fn restore_entity_attachments_after_scene_load(state: &mut State, view: &ActiveSaveView) {
    let mut saved = collect_saved_entity_attachments(view);

    // Si el id runtime del jugador ≠ id del manifest, remapear anclas de fusión/socket.
    if let (Some(saved_player), Some(actual_player)) =
        (view.player.as_ref(), state.play_character_entity)
        && saved_player.id != actual_player
        && saved_player.id != 0
    {
        let from = saved_player.id;
        let to = actual_player;
        let mut remapped = 0usize;
        for entry in &mut saved {
            if entry.parent_id == Some(from) {
                entry.parent_id = Some(to);
                remapped += 1;
            }
            if entry.attach_socket_host_id == Some(from) {
                entry.attach_socket_host_id = Some(to);
                remapped += 1;
            }
            if entry.entity_id == from {
                entry.entity_id = to;
                remapped += 1;
            }
        }
        if remapped > 0 {
            log::warn!("[Fusión] remap jugador {from} → {to} en {remapped} campo(s) de vínculo");
        }
    }

    // Siempre restaurar (aunque vacío) para limpiar estado stale tras clear de escena.
    state.restore_entity_attachments_from_saved(&saved);

    let excluded = state.play_character_movement_excluded_colliders().len();
    if !saved.is_empty() {
        log::info!(
            "[Fusión] exclusión de movimiento tras restore: {excluded} collider(s) (jugador + accesorios)"
        );
    }
}
