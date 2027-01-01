use super::paths::*;
use super::restore::*;
use super::snapshot::*;
use super::urgency::{load_anchors, scene_needs_full_world, split_by_urgency};
use super::*;
use crate::engine3d::engine::scene_stream::{DECODES_IN_FLIGHT, StreamItem};

pub fn ensure_model_cached(state: &mut State, path: &str) -> bool {
    state.poll_and_advance_model_preloads(MODEL_GPU_PARTS_DURING_SAVE_LOAD);
    match state.ensure_static_model_cached(path) {
        Ok(()) => true,
        Err(err) => {
            log::error!("no se pudo cachear modelo '{path}': {err}");
            false
        }
    }
}

/// Modelos 3D que la escena instancia al abrir el proyecto (vía `resources.models`).
pub fn collect_scene_required_model_ids(state: &State, view: &ActiveSaveView) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut push = |entity: &SavedEntity3D| {
        if !is_3d_model_file_entity(entity) {
            return;
        }
        if let Ok(id) = entity_model_cache_lookup(state, entity)
            && !ids.iter().any(|existing| existing == &id)
        {
            ids.push(id);
        }
    };
    for entity in &view.entities {
        push(entity);
    }
    if let Some(player) = view.player.as_ref() {
        push(player);
    }
    ids
}

pub fn log_load_step(total: Instant, step: &mut Instant, message: &str) {
    let step_ms = step.elapsed().as_millis() as u64;
    let total_ms = total.elapsed().as_millis() as u64;

    send_load_progress(message, Some(step_ms), Some(total_ms));
    *step = Instant::now();
}

/// Libera las cachés GPU/CPU de un recurso por escena al salir de su escena
/// (`docs/yaml/persistence/Save_Proyect_Model.yaml` — carga lazy por escena).
/// El registro conserva `raiasset_path`; al volver a necesitarse,
/// `ensure_static_model_cached` lo recarga desde el `.raiasset` en disco.
pub fn free_scene_model_gpu(state: &mut State, model_id: &str) {
    use crate::engine3d::config_3d::static_model_cache::play_character_cache_key;

    let play_key = play_character_cache_key(model_id);
    let mut removed_parts = Vec::new();
    let mut freed_static = false;
    if let Some(parts) = state.static_model_cache.remove(model_id) {
        freed_static = true;
        removed_parts.extend(parts);
    }
    if let Some(parts) = state.static_model_cache.remove(&play_key) {
        freed_static = true;
        removed_parts.extend(parts);
    }
    state.release_cached_model_parts(&removed_parts);
    let freed_asset = state.model_assets.remove(model_id).is_some();
    let freed_play = state.model_assets.remove(&play_key).is_some();
    state.raiasset_material_tex.remove(model_id);
    state.prune_unreferenced_skinned_gpu_meshes();
    if freed_static || freed_asset || freed_play {
        log::info!(
            "[load-pack] liberado modelo de escena {model_id} (static={freed_static}, asset={freed_asset}, play={freed_play})"
        );
    }
}

pub fn load_project_asset_stores(state: &mut State, project: &ProjectSaveData) {
    state.game_menu.clear_clips();
    state.script_engine.set_item_catalog(
        project
            .items
            .iter()
            .map(|item| (item.id.clone(), item.name.clone())),
    );
    state.footsteps.settings = project.footstepSettings.clone();
    state.footsteps.settings.sanitize();
    state.footsteps.biome_sounds = project
        .world_gen_biome_footsteps
        .clone()
        .unwrap_or_else(rai_engine_core::footsteps::default_biome_footsteps)
        .map(|sound| sound.trim().to_string());
    state.footsteps.mud_sound = project
        .world_gen_mud_footstep
        .as_deref()
        .unwrap_or(rai_engine_core::footsteps::DEFAULT_MUD_FOOTSTEP)
        .trim()
        .to_string();
    let snow = project.world_gen_biome_textures.as_ref().and_then(|list| {
        list.get(rai_engine_core::footsteps::biome_index("snow")?)?
            .clone()
    });
    state.set_surface_textures(snow, project.world_gen_mud_texture.clone());
    state
        .script_engine
        .set_footstep_settings(state.footsteps.settings.clone());
    for sound in &project.sounds {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadSound {
            id: sound.id.clone(),
            path: sound.path.clone(),
            name: sound.name.clone(),
        }));
    }
    for font in &project.fonts {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadFont {
            id: font.id.clone(),
            path: font.path.clone(),
            name: font.name.clone(),
        }));
    }
    for bg in &project.backgrounds {
        state.handle_command(EngineCommand::Common(
            EngineCommandCommon::LoadBackgroundAsset {
                id: bg.id.clone(),
                path: bg.path.clone(),
                name: bg.name.clone(),
            },
        ));
    }
    for img in &project.hud_images {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadHudImage {
            id: img.id.clone(),
            path: img.path.clone(),
            name: img.name.clone(),
        }));
    }
}

/// Mesh visual del jugador al restaurar: `model_id` del save, o el mesh empaquetado
/// de la demo (`model_male_base_mesh`) cuando el marcador es `[Player]`.
fn resolve_player_restore_model_id(state: &mut State, player: &SavedEntity3D) -> Option<String> {
    if let Ok(id) = entity_model_cache_lookup(state, player) {
        return Some(id);
    }
    let bundled = rai_engine_core::bundled_models::DEFAULT_PLAY_CHARACTER_MODEL_ID;
    let saved_id = player.model_id.as_deref().filter(|id| !id.is_empty());
    let use_bundled = match saved_id {
        None => entity_path_marker(&player.model) == Some("[Player]"),
        Some(id) => id == bundled,
    };
    if use_bundled {
        crate::engine3d::assets::bundled::ensure_bundled_default_player_model(state)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RestoreVisualAction {
    InstallNow,
    Defer,
    MissingFailed,
    MissingNotQueued,
}

fn restore_visual_action(visual_cold: bool, queued: bool, failed: bool) -> RestoreVisualAction {
    if failed {
        return RestoreVisualAction::MissingFailed;
    }
    if visual_cold {
        if queued {
            RestoreVisualAction::Defer
        } else {
            RestoreVisualAction::MissingNotQueued
        }
    } else {
        RestoreVisualAction::InstallNow
    }
}

/// Restaura jugador 3D desde manifest: mesh sin auto-escala, transform y cámara del save.
pub fn restore_player_from_manifest(
    state: &mut State,
    player: &SavedEntity3D,
    cam: &SavedConfigCamera,
) {
    use crate::engine3d::config_3d::character_anchor::{
        PLAY_CHARACTER_EDITOR_ORBIT_PITCH, PLAY_CHARACTER_EDITOR_ORBIT_YAW,
    };

    let pending = build_player_pending_restore_from_entity(player);
    let cache_key = resolve_player_restore_model_id(state, player);
    let feet = player_manifest_position_as_feet(state, player);
    let feet_v = glam::Vec3::from_array(feet);
    // En frío no se lee/sube el `.raiasset` en el hilo del motor: se encola y la
    // malla llega por el camino diferido del swap. Caliente se instala al momento.
    let visual_cold = cache_key
        .as_deref()
        .is_some_and(|model_id| !state.play_character_visual_cached(model_id));

    let id = state.ensure_play_character_shell(
        &player.name,
        "[Player]",
        cache_key.as_deref(),
        Some(player.id),
    );
    // Fuente de retarget persistida: registrada antes de instalar/encolar
    // la malla para que el binding (inmediato o diferido) la recoja al nacer.
    state.apply_retarget_source_from_restore(id, &pending.retarget_clips);

    let mut visual_deferred = false;
    if let Some(ref model_id) = cache_key {
        let failed = state.play_character_model_failed(model_id);
        let queued =
            visual_cold && !failed && state.queue_play_character_model_restore(id, model_id);
        match restore_visual_action(visual_cold, queued, failed) {
            RestoreVisualAction::MissingFailed => {
                log::error!(
                    "[restore] mesh base del jugador no disponible (asset fallido): {model_id}"
                );
            }
            RestoreVisualAction::Defer => {
                visual_deferred = true;
            }
            RestoreVisualAction::MissingNotQueued => {
                log::error!(
                    "[restore] no se pudo encolar la malla base del jugador (sin asset importado o ruta suelta): {model_id}"
                );
            }
            RestoreVisualAction::InstallNow => {
                // Caliente: la variante ya está en GPU, instalación directa sin espera.
                match state.install_play_character_visual_from_path(id, model_id) {
                    Ok(asset_key) => {
                        state.emit_entity_model_replaced_for_play_character(id, &asset_key);
                    }
                    Err(e) => {
                        log::error!(
                            "[restore] no se pudo instalar mesh base del jugador «{model_id}»: {e}"
                        )
                    }
                }
            }
        }
    }

    let rot_q = player
        .rotation
        .map(|r| glam::Quat::from_xyzw(r[0], r[1], r[2], r[3]));
    let scale = glam::Vec3::from_array(player.scale);
    state.apply_play_character_transform_editor(id, None, rot_q, Some(scale));
    if let Some(ref model_id) = cache_key {
        if let Some(bounds) = state.play_character_visual_local_bounds(model_id) {
            state.place_play_character_at_world_feet_with_bounds(id, bounds, feet_v, false);
        } else {
            state.place_play_character_at_world_feet(id, model_id, feet_v, false);
        }
    } else {
        state.set_play_character_feet_position(feet_v);
    }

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
        true,
        true,
    );
    apply_entity_scripts(state, id, pending.scripts.as_deref());
    apply_entity_animations(state, id, pending.animations.as_deref());
    state.entity_colision.insert(id, pending.colision);
    state.entity_hardness.insert(id, pending.hardness);
    state.set_entity_npc(id, pending.is_npc);
    state.set_entity_ground_blend(id, pending.ground_blend.unwrap_or(0.0));
    if let Some(config) = pending.npc_ai.filter(|_| pending.is_npc) {
        state.set_npc_ai(id, config);
    }
    if let Some(interactable) = pending.interactable.clone() {
        state.world.insert(id, interactable);
    }
    state.ensure_play_character_kinematic_only();
    state.reconcile_entity_physics_with_mesh(id);

    if visual_deferred {
        log::info!(
            "[restore] malla del jugador en cola diferida; el binding de animación se cierra al instalarla"
        );
    } else if !state.model_animation_bindings.contains_key(&id) {
        log::warn!(
            "[SHADER_MAT] ent={id} jugador sin animation binding tras restore — personaje puede verse sin texturas correctas"
        );
    }

    let follow_mode = cam.camera_follow_mode.as_deref().map(|m| match m {
        "follow_character" => crate::engine3d::ipc::PlayCameraFollowMode::FollowCharacter,
        _ => crate::engine3d::ipc::PlayCameraFollowMode::MoveWithCharacter,
    });
    let camera_view = cam.camera_view.as_deref().map(|v| match v {
        "over_shoulder" => crate::engine3d::ipc::PlayCameraView::OverShoulder,
        "third_person" => crate::engine3d::ipc::PlayCameraView::ThirdPerson,
        "top_down" => crate::engine3d::ipc::PlayCameraView::TopDown,
        "isometric" => crate::engine3d::ipc::PlayCameraView::Isometric,
        "side_scroller" => crate::engine3d::ipc::PlayCameraView::SideScroller,
        "front" => crate::engine3d::ipc::PlayCameraView::Front,
        "high_angle" => crate::engine3d::ipc::PlayCameraView::HighAngle,
        "fixed_tracking" => crate::engine3d::ipc::PlayCameraView::FixedTracking,
        // Missing or unknown value = first_person.
        _ => crate::engine3d::ipc::PlayCameraView::FirstPerson,
    });
    let yaw = cam.yaw.unwrap_or(PLAY_CHARACTER_EDITOR_ORBIT_YAW);
    let pitch = cam.pitch.unwrap_or(PLAY_CHARACTER_EDITOR_ORBIT_PITCH);
    state.apply_play_character_view(
        feet,
        yaw,
        pitch,
        cam.fov_y,
        cam.frustum_distance,
        follow_mode,
        camera_view,
        player.rotation,
        Some(player.scale),
        cam.camera_eye_position,
        cam.fps_camera_yaw,
        cam.fps_camera_pitch,
    );
    if let Some(pos) = cam.camera_fixed_position {
        state.play_camera_fixed_position = Some(glam::Vec3::from_array(pos));
    }
    state.play_camera_clip_radius = cam
        .camera_clip_radius
        .unwrap_or(crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_CAMERA_CLIP_RADIUS);
    state.camera_filters = cam.camera_filters.sanitized();
    if let Some(eye) = cam.camera_eye_position {
        state.play_camera_eye_position = glam::Vec3::from_array(eye);
        state.capture_play_camera_follow_offset();
    }
    if state.play_camera_view == crate::engine3d::ipc::PlayCameraView::FixedTracking
        && state.play_camera_fixed_position.is_none()
    {
        state.play_camera_fixed_position = Some(state.play_camera_eye_position);
    }
    if let Some(rot) = player.rotation {
        let rot_q = glam::Quat::from_xyzw(rot[0], rot[1], rot[2], rot[3]);
        state.apply_play_character_transform_editor(id, None, Some(rot_q), None);
        if state.uses_editor_viewport_camera() {
            state.ensure_editor_camera_entity();
            state.sync_editor_camera_entity_from_viewport();
        }
    }

    let char_path = cache_key
        .as_deref()
        .map(|id| state.model_library_path_for(id))
        .unwrap_or_else(|| "[Player]".to_string());
    send_event(&EngineEvent::CharacterLoaded {
        id,
        path: char_path,
    });
    state.emit_play_character_view_changed(true);
}

/// `player.position` en el manifest = pies en mundo (`build_player_snapshot`).
pub fn player_manifest_position_as_feet(_state: &State, player: &SavedEntity3D) -> [f32; 3] {
    player.position
}

pub fn apply_loaded_proyect_3d_with_scene(
    state: &mut State,
    project: &ProjectSaveData,
    forced_scene: Option<&SavedScene>,
) -> Result<ActiveSaveView, String> {
    if let Some(fbx_path) = project_fbx_reference(project) {
        return Err(format!(
            "Modelo FBX no soportado: «{fbx_path}». Convierte el modelo a .glb o .gltf e impórtalo de nuevo."
        ));
    }
    let load_started_at = Instant::now();
    let mut step_started = Instant::now();
    state.cancel_scene_stream();
    // Play-time level changes stay synchronous: their scripts run right away.
    let progressive = !state.synchronous_scene_mount && !state.preview_playing;
    state.restoring_save_manifest = true;
    let view = match forced_scene {
        Some(scene) => active_view_from_saved_scene(scene),
        None => match pick_active_save_view(project) {
            Ok(v) => v,
            Err(e) => {
                state.restoring_save_manifest = false;
                return Err(e);
            }
        },
    };
    let open_msg = format!(
        "Abriendo escena «{}» ({} entidades)…",
        view.sceneName,
        view.entities.len()
    );

    send_load_progress(&open_msg, None, None);
    if forced_scene.is_none() && state.mount_save_on_empty_world {
        state.mount_save_on_empty_world = false;
        log_load_step(
            load_started_at,
            &mut step_started,
            "Montando escena desde el proyecto",
        );
    } else {
        state.clear_scene_entities_for_save_load();
        state.apply_empty_3d_editor_defaults();
        log_load_step(
            load_started_at,
            &mut step_started,
            "Escena anterior vaciada, leyendo mundo",
        );
    }
    // El registro del bake tiene que existir **antes** de resolver los modelos del
    // manifiesto: el restore consulta el registro por la ruta canónica del GLB y,
    // si falta, importa el GLB entero. El reset de escena vacía el registro, así
    // que se vuelve a registrar aquí (idempotente; sin bake cae al GLB).
    let _ = crate::engine3d::assets::raptor_bake::ensure_demo_raptor_model(state);
    crate::engine3d::assets::weapon_demo_models::ensure_weapon_demo_models(state);
    crate::engine3d::assets::bundled_environment_models::ensure_bundled_environment_models(state);
    let game_style = project.gameStyle.as_str();
    let blueprints = &project.blueprints;
    let burst_load = needs_scene_burst_load(game_style, &view);
    let saved_player = view.player.clone();
    let saved_config_camera = view.config_camera.clone();

    let light_ambient = view.world.lightAmbient.unwrap_or(DEFAULT_LIGHT_AMBIENT);
    let light_intensity = view.world.lightIntensity.unwrap_or(DEFAULT_LIGHT_INTENSITY);
    let shadow_darkness = view.world.shadowDarkness.unwrap_or(DEFAULT_SHADOW_DARKNESS);

    let depth = view.world.worldDepth.unwrap_or(50.0);
    let width = view.world.worldWidth.max(1.0);
    let center_x = view.world.worldCenterX;
    let center_z = view.world.worldCenterZ;
    // Cargar un proyecto reemplaza el mundo: no disparar el crecimiento
    // automático del plugin antes de restaurar su sección `worldGen3d`.
    state.worldgen.generated = false;
    state.worldgen.biome_columns.clear();
    state.worldgen.surface_columns.clear();
    state.worldgen.blend_settings =
        crate::engine3d::config_3d::worldgen::ground_blend::BlendSettings::from_project(
            project.worldGen3d.as_ref(),
            project.worldGenBiomeScatter.as_ref(),
        );
    state.handle_command(EngineCommand::Only3d(EngineCommand3dOnly::Scene(
        SceneCommand::SetWorldBounds {
            north: (depth * 0.5 - center_z).max(1.0),
            south: (depth * 0.5 + center_z).max(1.0),
            east: (width * 0.5 + center_x).max(1.0),
            west: (width * 0.5 - center_x).max(1.0),
            height: Some(view.world.worldHeight),
        },
    )));
    state.handle_command(EngineCommand::Common(EngineCommandCommon::SetGridVisible {
        visible: view.world.gridVisible,
    }));
    state.handle_command(EngineCommand::Common(
        EngineCommandCommon::SetGridCellSize {
            size: view.world.gridCellSize,
        },
    ));
    let target_fps = if view.world.targetFps.is_finite() && view.world.targetFps >= 0.0 {
        view.world.targetFps as u64
    } else {
        0
    };
    state.handle_command(EngineCommand::Common(EngineCommandCommon::SetTargetFps {
        fps: target_fps,
    }));
    if let Some(gravity) = view.world.gravity {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::SetGravity {
            gravity,
        }));
    }
    state.handle_command(EngineCommand::Only3d(EngineCommand3dOnly::Scene(
        SceneCommand::SetDirectionalLight {
            ambient: Some(light_ambient),
            intensity: Some(light_intensity),
            shadow_darkness: Some(shadow_darkness),
            sun_cycle_enabled: None,
            sun_rise_cardinal: None,
            sun_cycle_day: None,
            sun_cycle_night: None,
            sun_cycle_phase: None,
        },
    )));
    crate::engine3d::config_3d::entity_textures::apply_graphics_settings_from_world_wire(
        state,
        view.world.graphicsTextureTier.as_deref(),
    );
    crate::engine3d::config_3d::reflection_settings::apply_reflection_settings_from_world_wire(
        state,
        view.world.reflectionTier.as_deref(),
        view.world.reflectionProbes,
        view.world.reflectionMode.as_deref(),
        view.world.rtTier.as_deref(),
    );
    crate::engine3d::config_3d::shadow_settings::apply_shadow_settings_from_world_wire(
        state,
        view.world.shadowTier.as_deref(),
    );
    crate::engine3d::config_3d::msaa_settings::apply_msaa_settings_from_world_wire(
        state,
        view.world.msaaTier.as_deref(),
    );
    crate::engine3d::config_3d::ssaa_settings::apply_ssaa_settings_from_world_wire(
        state,
        view.world.ssaaTier.as_deref(),
    );
    let taa_enabled = view.world.taaEnabled.unwrap_or(false);
    let taa_blend = view.world.taaBlend.unwrap_or(0.2);
    let taa_jitter_scale = view.world.taaJitterScale.unwrap_or(1.0);
    state.set_taa(taa_enabled, Some(taa_blend), Some(taa_jitter_scale));
    crate::engine3d::config_3d::model_lod::apply_model_lod_from_world_wire(
        state,
        view.world.lodEnabled,
        view.world.lod1Distance,
        view.world.lod2Distance,
    );
    // Partículas GPU-driven (F5): sustituye el sistema por el snapshot de esta escena.
    // `None` = escena sin emisores (p. ej. placeholder nuevo); no reutilizar la escena anterior.
    if let Some(particles) = &view.world.particles {
        state.restore_particles_from_value(particles);
    }
    send_event(&EngineEvent::GraphicsTextureTierChanged {
        tier: state.graphics_texture_tier.wire().to_string(),
    });
    send_event(&EngineEvent::ReflectionTierChanged {
        tier: state.reflection_tier.wire().to_string(),
    });
    send_event(&EngineEvent::ReflectionModeChanged {
        mode: state.reflection_mode.wire().to_string(),
    });
    send_event(&EngineEvent::RtTierChanged {
        tier: state.rt_tier.wire().to_string(),
    });
    send_event(&EngineEvent::ReflectionProbesChanged {
        enabled: state.reflection_probes_enabled,
    });
    send_event(&EngineEvent::ShadowTierChanged {
        tier: state.shadow_tier.wire().to_string(),
    });
    send_event(&EngineEvent::MsaaTierChanged {
        tier: state.msaa_tier.wire().to_string(),
        sample_count: state.msaa_sample_count,
    });
    send_event(&EngineEvent::SsaaTierChanged {
        tier: state.ssaa_tier.wire().to_string(),
        scale: state.ssaa_scale,
    });
    send_event(&EngineEvent::TaaChanged {
        enabled: state.taa_enabled,
        blend: Some(state.taa_blend),
        jitter_scale: Some(state.taa_jitter_scale),
    });
    send_event(&EngineEvent::ModelLodChanged {
        enabled: state.model_lod_enabled,
        lod1_distance_m: state.model_lod1_distance_m,
        lod2_distance_m: state.model_lod2_distance_m,
    });
    if forced_scene.is_none() {
        load_project_asset_stores(state, project);
    }
    log_load_step(
        load_started_at,
        &mut step_started,
        "Sonidos y fondos registrados",
    );
    if let Some(resources) = &project.resources {
        let extract_dir = rai_engine_core::startup_config::extract_dir().unwrap_or_default();
        let extract_path = std::path::Path::new(extract_dir.as_str());
        // Recursos por escena: liberar GPU de modelos de otras escenas antes de
        // registrar los de la escena activa (docs Save_Proyect_Model.yaml).
        for res in &resources.models {
            if res.scene_id.is_some_and(|sid| sid != view.sceneId) {
                free_scene_model_gpu(state, &res.id);
            }
        }
        for res in &resources.models {
            if forced_scene.is_some() && state.imported_model_registry.get(&res.id).is_none() {
                continue;
            }
            let is_scene_scoped = res.scene_id.is_some();
            let belongs_to_active = res.scene_id.is_none_or(|sid| sid == view.sceneId);
            let asset_disk = resolve_manifest_asset_path(&res.asset, extract_path, &res.id);
            if !asset_disk.is_file() {
                let message = format!(
                    "Modelo importado faltante en el proyecto: {} ({})",
                    res.name,
                    asset_disk.display()
                );
                if belongs_to_active {
                    log::error!(
                        "[load] .raiasset no encontrado: {} (model_id={})",
                        asset_disk.display(),
                        res.id
                    );
                    send_event(&EngineEvent::Error { message });
                } else {
                    log::warn!(
                        "[load] .raiasset de escena {} no encontrado (model_id={}): {}",
                        res.scene_id.unwrap_or_default(),
                        res.id,
                        asset_disk.display()
                    );
                }
                continue;
            }
            // Un asset por tier: se sirve el del tier activo (o el más cercano)
            // aunque el manifiesto guarde la ruta sin sufijo de tier.
            let asset_disk = match asset_disk.parent() {
                Some(dir) => crate::engine3d::assets::registry::pick_tier_asset(
                    dir,
                    &res.id,
                    state.graphics_texture_tier.max_dimension(),
                )
                .map(|(_, path)| path)
                .unwrap_or(asset_disk),
                None => asset_disk,
            };
            log::info!(
                "[load-pack] registro «{}» (scope: {})",
                res.name,
                if is_scene_scoped { "escena" } else { "global" }
            );
            let source_path = source_path_for_imported_model(project, &res.id, extract_path);
            // The material→texture map arrives with the mesh decode: reading
            // every asset here only duplicated that work on the engine thread.
            state
                .imported_model_registry
                .insert(crate::engine3d::assets::ImportedModelEntry {
                    model_id: res.id.clone(),
                    name: res.name.clone(),
                    category: crate::engine3d::ipc::normalize_model_library_category(Some(
                        res.model_type.as_str(),
                    )),
                    state: rai_engine_core::assets::AssetState::Ready,
                    raiasset_path: asset_disk.clone(),
                    source_path: source_path.clone(),
                    source_size: 0,
                    source_mtime_secs: 0,
                    importer_version: res.importer_version,
                });
            state
                .imported_model_registry
                .link_imported_model_aliases(&res.id, &source_path);
            match res.scene_id {
                Some(scene_id) => {
                    state.model_scene_ids.insert(res.id.clone(), scene_id);
                }
                None => {
                    state.model_scene_ids.remove(&res.id);
                }
            }
            if res.global.unwrap_or(false) {
                state.globalized_models.insert(res.id.clone());
            } else {
                state.globalized_models.remove(&res.id);
            }
            let asset_rel = relative_raiasset_manifest_path(&res.id);
            let category = crate::engine3d::ipc::normalize_model_library_category(Some(
                res.model_type.as_str(),
            ));
            let existing_key = state
                .model_store
                .iter()
                .find(|(_, entry)| entry.model_id.as_deref() == Some(res.id.as_str()))
                .map(|(key, _)| key.clone());
            let key = existing_key.unwrap_or_else(|| {
                if is_imported_model_id(&source_path) {
                    source_path.clone()
                } else {
                    state.model_path_key(&source_path)
                }
            });
            if let Some(entry) = state.model_store.get_mut(&key) {
                entry.name = res.name.clone();
                entry.category = category;
                entry.raiasset_path = Some(asset_rel);
                entry.model_id = Some(res.id.clone());
            } else {
                state.model_store.insert(
                    key,
                    crate::engine3d::ipc::ModelStoreEntry {
                        name: res.name.clone(),
                        category,
                        model_id: Some(res.id.clone()),
                        raiasset_path: Some(asset_rel),
                        ..Default::default()
                    },
                );
            }
        }
        for entity in view.entities.iter().chain(view.player.iter()) {
            if let Ok(model_id) = entity_model_cache_lookup(state, entity) {
                state
                    .imported_model_registry
                    .link_imported_model_aliases(&model_id, &entity.model);
            }
        }
    } else if !collect_scene_required_model_ids(state, &view).is_empty() {
        state.restoring_save_manifest = false;
        return Err(
            "Manifest sin resources.models pero la escena referencia modelos 3D importados."
                .to_string(),
        );
    }
    let burst_load_planned = burst_load;
    log_load_step(
        load_started_at,
        &mut step_started,
        "Modelos importados: carga lazy al instanciar entidades",
    );

    let mut model_load_queue: Vec<(String, PendingRestore, &SavedEntity3D)> = Vec::new();
    let mut deferred: Vec<StreamItem> = Vec::new();

    state
        .world
        .reserve_ids(view.entities.iter().chain(view.player.iter()).map(|e| e.id));
    for entity in &view.entities {
        state.poll_and_advance_model_preloads(MODEL_GPU_PARTS_DURING_SAVE_LOAD);
        let transform = resolve_saved_entity_transform(entity);
        let pending = build_generic_pending_restore(entity, transform, blueprints);
        // Primitives are rebuilt with `spawn`; they take their saved id too.
        state.world.set_next_id(Some(pending.saved_entity_id));

        match restore_route(entity) {
            "player" => {
                log::warn!(
                    "manifest: entidad player en entities ignorada; usar objeto player del manifest"
                );
            }
            _ if is_collider_path(&entity.model) => {
                if let Some(id) = state.restore_collider_plane_from_save(
                    &entity.name,
                    entity.position,
                    entity.scale,
                    entity.rotation,
                    None,
                ) {
                    apply_full_entity_restore(state, id, &pending, "[Colisionador]", false, false);
                }
            }
            _ if is_execution_area_path(&entity.model) => {
                if let Some(id) = state.restore_trigger_plane_from_save(
                    &entity.name,
                    entity.position,
                    entity.scale,
                    entity.rotation,
                    None,
                ) {
                    apply_full_entity_restore(state, id, &pending, "[ExecutionArea]", false, false);
                }
            }
            _ if is_demo_invisible_wall_path(&entity.model) => {
                use crate::engine3d::config_3d::plane_tools::{
                    DEMO_INVISIBLE_WALL_MARKER, PlaneToolKind,
                };
                if let Some(id) = state.spawn_demo_plane_wall(
                    PlaneToolKind::Collider,
                    DEMO_INVISIBLE_WALL_MARKER,
                    &entity.name,
                    entity.position,
                    entity.scale,
                    false,
                    None,
                    entity.rotation,
                ) {
                    apply_full_entity_restore(
                        state,
                        id,
                        &pending,
                        "[DemoInvisibleWall]",
                        false,
                        false,
                    );
                }
            }
            _ if is_demo_trigger_wall_path(&entity.model) => {
                use crate::engine3d::config_3d::plane_tools::{
                    DEMO_TRIGGER_WALL_MARKER, PlaneToolKind,
                };
                if let Some(id) = state.spawn_demo_plane_wall(
                    PlaneToolKind::ExecutionArea,
                    DEMO_TRIGGER_WALL_MARKER,
                    &entity.name,
                    entity.position,
                    entity.scale,
                    false,
                    None,
                    entity.rotation,
                ) {
                    apply_full_entity_restore(
                        state,
                        id,
                        &pending,
                        "[DemoTriggerWall]",
                        false,
                        false,
                    );
                }
            }
            _ if is_template_prop_path(&entity.model) => {
                match state.restore_template_prop(&entity.name, &entity.model) {
                    Some(id) => {
                        apply_full_entity_restore(state, id, &pending, &entity.model, false, false);
                    }
                    None => log::error!("entidad '{}': demo no reconocida", entity.name),
                }
            }
            _ if is_parkour_cylinder_path(&entity.model) => {
                state.spawn_parkour_cylinder(&entity.name, entity.position, entity.scale);
                if let Some(id) = state.scenario_entities.last().copied() {
                    apply_full_entity_restore(
                        state,
                        id,
                        &pending,
                        "[ParkourCylinder]",
                        false,
                        false,
                    );
                }
            }
            _ if is_parkour_wall_path(&entity.model) => {
                state.spawn_parkour_wall(&entity.name, entity.position, entity.scale);
                if let Some(id) = state.scenario_entities.last().copied() {
                    apply_full_entity_restore(state, id, &pending, "[ParkourWall]", false, false);
                }
            }
            _ if is_editor_box_path(&entity.model) => {
                state.spawn_editor_box(&entity.name, entity.position, entity.scale);
                if let Some(id) = state.scenario_entities.last().copied() {
                    apply_full_entity_restore(state, id, &pending, "[EditorBox]", false, false);
                }
            }
            _ if is_box_path(&entity.model) => {
                if let Some(shape) = entity.box_shape.clone() {
                    // The saved transform scale is authoritative; legacy files
                    // may still carry an older snapshot size here.
                    let shape = crate::engine3d::config_3d::box_shape_sync::prepare_box_shape_for_saved_scale(
                        shape,
                        entity.scale,
                    );
                    state.spawn_user_box_with_shape(
                        &entity.name,
                        entity.position,
                        entity.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                        shape,
                    );
                } else {
                    state.spawn_user_box(&entity.name, entity.position, entity.scale);
                }
                if let Some(id) = state.scenario_entities.last().copied() {
                    let shape = entity.box_shape.clone();
                    apply_full_entity_restore(state, id, &pending, "[Box]", false, false);
                    if let Some(shape) = shape
                        && !shape.collision
                    {
                        state.physics.remove_entity_body(id);
                        state.entity_colision.insert(id, false);
                    }
                }
            }
            crate::engine3d::merge::MERGED_MARKER => {
                let Some(mesh) = entity.merged_mesh.clone() else {
                    log::error!("entidad fusionada '{}' sin malla", entity.name);
                    continue;
                };
                let spawn = crate::engine3d::merge::spawn::MergedSpawn {
                    id: Some(pending.saved_entity_id),
                    name: entity.name.clone(),
                    position: entity.position,
                    rotation: entity.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                    scale: entity.scale,
                    mesh,
                    colision: entity.colision,
                    category: Some(entity.category.clone()),
                };
                match state.spawn_merged_entity(spawn) {
                    Ok(id) => apply_full_entity_restore(
                        state,
                        id,
                        &pending,
                        crate::engine3d::merge::MERGED_MARKER,
                        true,
                        false,
                    ),
                    Err(message) => log::error!("entidad '{}': {message}", entity.name),
                }
            }
            _ if is_reflection_probe_path(&entity.model) => {
                let radius = (entity.scale[0].abs() * 0.5).max(0.15);
                let id = state.spawn_reflection_probe_entity(&entity.name, entity.position, radius);
                apply_full_entity_restore(state, id, &pending, "[ReflectionProbe]", false, false);
            }
            "sun" => {
                state.spawn_sun(&entity.name, entity.position, entity.scale);
                if let Some(id) = state.sun_entity {
                    apply_full_entity_restore(state, id, &pending, "[Sun]", true, false);
                }
            }
            "ground" => {
                state.spawn_ground_plane(entity.position, entity.scale);
                if let Some(id) = state.ground_entity_id() {
                    apply_full_entity_restore(state, id, &pending, "[Ground]", true, false);
                }
            }
            _ if is_ball_path(&entity.model) => {
                let diameter = entity
                    .scale
                    .into_iter()
                    .fold(f32::INFINITY, f32::min)
                    .max(0.15);
                let physics_type = entity.physics_type.as_deref().unwrap_or("dynamic");
                let id = state.spawn_physics_ball(
                    &entity.name,
                    entity.position,
                    [diameter, diameter, diameter],
                    physics_type,
                );
                apply_full_entity_restore(state, id, &pending, "[Ball]", false, false);
            }
            "environment" | "object" | "character" | "weapon" | "projectile" | "animal"
            | "creature"
                if is_3d_model_file_entity(entity) =>
            {
                let model_key = match entity_model_cache_lookup(state, entity) {
                    Ok(id) => id,
                    Err(e) => {
                        log::error!("{e}");
                        continue;
                    }
                };
                model_load_queue.push((model_key.clone(), pending.clone(), entity));

                if !burst_load_planned {
                    if !ensure_model_cached(state, &model_key) {
                        continue;
                    }
                    if let Ok(id) = state.spawn_cached_model_from_save(
                        &model_key,
                        pending.transform.position,
                        pending.transform.rotation,
                        pending.transform.scale,
                        pending.name.as_deref(),
                        pending.entity_category.clone(),
                        pending.blueprint_id.clone(),
                        pending.physics_enabled,
                        &pending.physics_type,
                        Some(pending.saved_entity_id),
                        true,
                    ) {
                        apply_full_entity_restore(state, id, &pending, &model_key, false, false);
                    }
                }
            }
            other => {
                log::warn!(
                    "entidad category='{other}' model='{}' ignorada en carga 3D",
                    entity.model
                );
            }
        }
    }

    state.world.set_next_id(None);

    log_load_step(
        load_started_at,
        &mut step_started,
        &format!(
            "Entidades del manifest procesadas ({})",
            view.entities.len()
        ),
    );

    if burst_load_planned {
        state.poll_and_advance_model_preloads(MODEL_GPU_PARTS_DURING_SAVE_LOAD);

        let essential = if progressive {
            let (essential, far) = split_by_urgency(state, &view, model_load_queue);
            deferred = far;
            essential
        } else {
            model_load_queue
        };

        let mut queued_ids: Vec<String> = Vec::new();
        for (model_id, _, _) in &essential {
            if !queued_ids.contains(model_id) {
                queued_ids.push(model_id.clone());
            }
        }
        // Decode off the engine thread in small batches, then upload.
        for batch in queued_ids.chunks(DECODES_IN_FLIGHT) {
            for model_id in batch {
                state.decode_model_in_background(model_id);
            }
            for model_id in batch {
                if !ensure_model_cached(state, model_id) {
                    log::error!("no se pudo cachear modelo '{model_id}' para burst load");
                }
            }
        }

        for (path, pending, _) in essential {
            state.poll_and_advance_model_preloads(MODEL_GPU_PARTS_DURING_SAVE_LOAD);
            if !ensure_model_cached(state, &path) {
                continue;
            }
            if let Ok(id) = state.spawn_cached_model_from_save(
                &path,
                pending.transform.position,
                pending.transform.rotation,
                pending.transform.scale,
                pending.name.as_deref(),
                pending.entity_category.clone(),
                pending.blueprint_id.clone(),
                pending.physics_enabled,
                &pending.physics_type,
                Some(pending.saved_entity_id),
                true,
            ) {
                apply_full_entity_restore(state, id, &pending, &path, false, false);
            }
        }
    }

    // El sol ya existe en escena: aplicar su configuración guardada aquí para
    // que la fase guardada recoloque el icono en su órbita exacta.
    state.apply_sun_cycle_settings(
        view.world.sunCycleEnabled,
        view.world.sunRiseCardinal.as_deref(),
        view.world.sunCycleDay,
        view.world.sunCycleNight,
        view.world.sunCyclePhase,
    );
    state.set_sun_hidden(view.world.sunHidden.unwrap_or(false));

    match (saved_player.as_ref(), saved_config_camera.as_ref()) {
        (Some(player_entity), Some(cam)) => {
            restore_player_from_manifest(state, player_entity, cam);
        }
        (Some(_), None) => {
            log::error!("[load_proyect] proyecto 3D requiere config_camera en manifest");
        }
        (None, _) => {
            if !view.entities.is_empty() {
                log::error!("[load_proyect] proyecto 3D requiere player en manifest");
            }
        }
    }

    // Placing the player re-centres the orbit on it; the saved pivot wins.
    if let Some(camera) = view.config_editor_camera.as_ref() {
        state.editor_orbit_target = glam::Vec3::from_array(camera.position);
        state.ensure_editor_camera_entity();
        state.sync_editor_camera_entity_from_viewport();
    }

    if burst_load_planned {
        log_load_step(
            load_started_at,
            &mut step_started,
            "Modelos 3D instanciados",
        );
    }

    if let (Some(player_entity), Some(id)) = (saved_player.as_ref(), state.play_character_entity)
        && let Some(bindings) = map_control_bindings(player_entity.controls.as_ref())
    {
        state.handle_command(crate::engine3d::ipc::EngineCommand::Common(
            EngineCommandCommon::SetControlBindings { id, bindings },
        ));
    }

    for id in state.world.entities().to_vec() {
        state.reconcile_entity_physics_with_mesh(id);
    }

    // The User Interface lives in memory across scene switches; only a project
    // load reads it.
    if forced_scene.is_none() {
        state.ui_scopes.reset(view.sceneId, &project.ui_selections);
        state.import_player_ui_text_boxes_from_save(&project.player_ui_text_boxes);
        state.import_player_ui_buttons_from_save(&project.player_ui_buttons);
        state.import_player_ui_images_from_save(&project.player_ui_images);
        state.import_player_ui_objects_from_save(&project.player_ui_objects);
        state.import_player_ui_text_inputs_from_save(&project.player_ui_text_inputs);
        state.import_player_ui_ranges_from_save(&project.player_ui_ranges);
        state.import_player_ui_selects_from_save(&project.player_ui_selects);
        state.import_player_ui_radios_from_save(&project.player_ui_radios);
        state.import_player_ui_life_bars_from_save(&project.player_ui_life_bars);
        state.load_player_life(project.player_life);
        state.import_ui_menus_from_save(&project.menuUiScreens);
        let menu_screens = state.ui_menu_catalog(&project.menuUiScreens);
        state.set_ui_screen_catalog("menu", &menu_screens);
        let player_screens: Vec<crate::engine3d::ipc::PlayerUiScreenInfo> = project
            .playerUiScreens
            .iter()
            .map(|s| crate::engine3d::ipc::PlayerUiScreenInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                script_rhai: s.script_rhai.clone(),
                open_key: s.open_key.clone(),
                open_sound: s.open_sound.clone(),
                back_sound: s.back_sound.clone(),
                scene_id: s.scene_id,
            })
            .collect();
        state.set_ui_screen_catalog("player", &player_screens);
        for (kind, list) in [
            ("belt", &project.beltUiScreens),
            ("life", &project.lifeUiScreens),
        ] {
            let screens = state.ui_menu_catalog(list);
            state.set_ui_screen_catalog(kind, &screens);
        }
    }
    let clips = if view.pieceAnimations.is_empty() {
        project.pieceAnimations.clone()
    } else {
        view.pieceAnimations.clone()
    };
    state.set_piece_clips_silent(clips);
    restore_entity_sockets_after_scene_load(state, &view);
    restore_entity_bone_physics_after_scene_load(state, &view);
    restore_entity_projectile_config_after_scene_load(state, &view);
    restore_entity_attachments_after_scene_load(state, &view);
    let anchors = progressive.then(|| load_anchors(state, &view));
    deferred.extend(state.restore_worldgen_3d(project, anchors.as_deref()));
    state.restoring_save_manifest = false;
    state.scene_stream.needs_full_world = scene_needs_full_world(state, project, &view);
    state.begin_scene_stream(deferred);
    let done_msg = format!(
        "Carga terminada — escena «{}» ({} entidades)",
        view.sceneName,
        view.entities.len()
    );
    let elapsed_ms = load_started_at.elapsed().as_millis() as u64;
    state.when_scene_ready(move |state| {
        state.water_resettle();
        log::info!("[load-pack] {done_msg}");
        send_load_progress(&done_msg, None, Some(elapsed_ms));
    });
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::{RestoreVisualAction, restore_visual_action};

    #[test]
    fn loading_a_scene_never_seeds_defaults() {
        let source = include_str!("scene.rs");
        for call in [
            concat!("seed_default", "_"),
            concat!("apply_3d_template", "_content"),
            concat!("ensure_demo", "_plane_walls"),
            concat!("ensure_particle", "_demo_row"),
        ] {
            assert!(!source.contains(call), "{call}");
        }
    }
    #[test]
    fn restore_visual_action_defers_cold_model_without_blocking() {
        assert_eq!(
            restore_visual_action(true, true, false),
            RestoreVisualAction::Defer
        );
    }

    #[test]
    fn restore_visual_action_installs_hot_cached_model() {
        assert_eq!(
            restore_visual_action(false, false, false),
            RestoreVisualAction::InstallNow
        );
    }

    #[test]
    fn restore_visual_action_reports_failed_asset_immediately() {
        assert_eq!(
            restore_visual_action(true, false, true),
            RestoreVisualAction::MissingFailed
        );
        assert_eq!(
            restore_visual_action(false, false, true),
            RestoreVisualAction::MissingFailed
        );
    }

    #[test]
    fn restore_visual_action_reports_missing_when_queue_rejected() {
        assert_eq!(
            restore_visual_action(true, false, false),
            RestoreVisualAction::MissingNotQueued
        );
    }
}
