use std::path::Path;
use std::time::Instant;

use crate::engine2d::ipc::{
    AnimationFrameData, ControlBindingsData, ControlScriptData, EngineCommand, EngineCommand2dOnly,
    EngineCommandCommon, EntityRestoreAnimation, EntityRestorePhysics, EntityRestoreScript,
    EntityRestoreTransform, HudImageInfo, ImportSceneCamera2d, ImportSceneEntity,
    ImportScenePayload, ImportSceneSprite, ImportSceneWorld, PlayerUiScreenInfo,
    ProjectLoaded2dCamera2d, ProjectLoaded2dEvent, ProjectLoaded2dSceneTab, ProjectLoaded2dWorld,
    send_load_progress, send_project_loaded_2d_event,
};

use super::super::State;
use super::manifest::{
    ActiveSaveView, DEFAULT_CAMERA_2D_HALF_H, ProjectSaveData, SavedAnimation, SavedBlueprint,
    SavedControlBindings, SavedEntity, SavedScript,
};
use super::resolve::entity_path_marker;

fn promote_legacy_player(
    player: Option<SavedEntity>,
    entities: &mut Vec<SavedEntity>,
) -> Option<SavedEntity> {
    if let Some(p) = player {
        return Some(p);
    }
    // Legacy migration: old 2D saves stored the playable character inside entities.
    // Prefer an explicit [Player]-marked character; otherwise, if there is exactly
    // one character entity, promote it as the real player.
    let explicit_idx = entities.iter().position(|e| {
        e.kind == "character"
            && (e.path == "[Player]" || entity_path_marker(&e.path) == Some("[Player]"))
    });
    let idx = explicit_idx.or_else(|| {
        let char_indices: Vec<usize> = entities
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (e.kind == "character").then_some(i))
            .collect();
        (char_indices.len() == 1).then(|| char_indices[0])
    })?;
    Some(entities.remove(idx))
}

pub(in crate::engine2d::engine) fn pick_active_save_view(
    project: &ProjectSaveData,
) -> Result<ActiveSaveView, String> {
    if !project.scenes.is_empty() {
        let active = project
            .activeSceneId
            .and_then(|id| project.scenes.iter().find(|s| s.id == id))
            .or_else(|| project.scenes.first())
            .ok_or_else(|| "escenas vacías en manifest".to_string())?;
        let mut entities = active.entities.clone();
        let player = promote_legacy_player(active.player.clone(), &mut entities);
        return Ok(ActiveSaveView {
            world: active.world.clone(),
            backgroundPath: active.backgroundPath.clone(),
            entities,
            player,
            camera2d: active.camera2d.clone(),
            sprites: active.sprites.clone(),
            sceneId: active.id,
            sceneName: active.name.clone(),
        });
    }

    let world = project
        .world
        .clone()
        .ok_or_else(|| "manifest sin world ni scenes".to_string())?;
    let mut entities = project.entities.clone();
    let player = promote_legacy_player(project.player.clone(), &mut entities);

    Ok(ActiveSaveView {
        world,
        backgroundPath: project.backgroundPath.clone(),
        entities,
        player,
        camera2d: project.camera2d.clone(),
        sprites: project.sprites.clone(),
        sceneId: 1,
        sceneName: String::new(),
    })
}

fn is_player_path(p: &str) -> bool {
    entity_path_marker(p) == Some("[Player]")
}

fn find_blueprint<'a>(id: &str, blueprints: &'a [SavedBlueprint]) -> Option<&'a SavedBlueprint> {
    blueprints.iter().find(|bp| bp.id == id)
}

fn map_restore_animations(
    anims: Option<&Vec<SavedAnimation>>,
) -> Option<Vec<EntityRestoreAnimation>> {
    anims.map(|list| {
        list.iter()
            .map(|anim| EntityRestoreAnimation {
                name: anim.name.clone(),
                frames: anim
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
                    .collect(),
                fps: anim.fps,
                loop_: anim.r#loop,
                flip_horizontal: !(anim.facing_right.unwrap_or(true)),
                audio_path: anim.audio_path.clone(),
                scripts: anim
                    .scripts
                    .as_ref()
                    .map(|scripts| {
                        scripts
                            .iter()
                            .map(|s| crate::engine2d::ipc::AnimScriptData {
                                name: s.name.clone(),
                                source: s.source.clone(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                is_cancelable: anim.is_cancelable.unwrap_or(true),
                is_default: anim.is_default.unwrap_or(false),
                root_motion: anim.root_motion.unwrap_or(false),
            })
            .collect()
    })
}

fn map_restore_scripts(scripts: Option<&Vec<SavedScript>>) -> Option<Vec<EntityRestoreScript>> {
    scripts.map(|list| {
        list.iter()
            .map(|s| EntityRestoreScript {
                path: s.name.clone(),
                source: s.source.clone(),
            })
            .collect()
    })
}

fn map_control_bindings(bindings: Option<&SavedControlBindings>) -> Option<ControlBindingsData> {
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

struct EntityRestoreResolved {
    rotation: [f32; 4],
    scale: [f32; 3],
    physics_enabled: bool,
    physics_type: String,
    animations: Option<Vec<EntityRestoreAnimation>>,
    scripts: Option<Vec<EntityRestoreScript>>,
    control_bindings: Option<ControlBindingsData>,
}

fn resolve_entity_restore(
    entity: &SavedEntity,
    blueprints: &[SavedBlueprint],
) -> EntityRestoreResolved {
    let bp = entity
        .blueprint_id
        .as_deref()
        .and_then(|id| find_blueprint(id, blueprints));
    let is_player = is_player_path(&entity.path);
    let physics_enabled = if is_player {
        true
    } else {
        bp.and_then(|b| b.physics_enabled)
            .or(entity.physics_enabled)
            .unwrap_or(false)
    };
    let physics_type = if is_player {
        "dynamic".to_string()
    } else {
        bp.and_then(|b| b.physics_type.clone())
            .or_else(|| entity.physics_type.clone())
            .unwrap_or_else(|| "static".to_string())
    };

    EntityRestoreResolved {
        rotation: bp
            .and_then(|b| b.rotation)
            .or(entity.rotation)
            .unwrap_or([0.0, 0.0, 0.0, 1.0]),
        scale: bp.map(|b| b.scale).unwrap_or(entity.scale),
        animations: map_restore_animations(
            bp.and_then(|b| b.animations.as_ref())
                .or(entity.animations.as_ref()),
        ),
        scripts: map_restore_scripts(
            bp.and_then(|b| b.scripts.as_ref())
                .or(entity.scripts.as_ref()),
        ),
        control_bindings: map_control_bindings(
            bp.and_then(|b| b.control_bindings.as_ref())
                .or(entity.control_bindings.as_ref()),
        ),
        physics_enabled,
        physics_type,
    }
}

fn build_import_scene_entity(
    entity: &SavedEntity,
    blueprints: &[SavedBlueprint],
    is_player: bool,
) -> ImportSceneEntity {
    let restore = resolve_entity_restore(entity, blueprints);
    let legacy_player_marker = is_player_path(&entity.path);

    ImportSceneEntity {
        id: entity.id,
        kind: entity.kind.clone(),
        path: entity.path.clone(),
        name: entity.name.clone().filter(|n| !n.trim().is_empty()),
        transform: EntityRestoreTransform {
            position: entity.position,
            rotation: restore.rotation,
            scale: restore.scale,
        },
        physics: if restore.physics_enabled {
            Some(EntityRestorePhysics {
                enabled: true,
                body_type: restore.physics_type,
            })
        } else {
            None
        },
        animations: restore.animations,
        scripts: restore.scripts,
        control_bindings: restore.control_bindings,
        points: entity.points,
        // Legacy [Player]-marker entities were loaded without scale override.
        omit_scale: legacy_player_marker,
        skip_transform: false,
        apply_initial_animation_frame: Some(true),
        projectile: entity.projectile.clone(),
        hardness: entity.hardness,
        is_player,
    }
}

pub(in crate::engine2d::engine) fn build_import_scene_payload(
    view: &ActiveSaveView,
    blueprints: &[SavedBlueprint],
) -> ImportScenePayload {
    let camera = view
        .camera2d
        .as_ref()
        .map(|c| ImportSceneCamera2d {
            x: c.x,
            y: c.y,
            half_h: c.halfH,
        })
        .or({
            Some(ImportSceneCamera2d {
                x: 0.0,
                y: 0.0,
                half_h: DEFAULT_CAMERA_2D_HALF_H,
            })
        });

    let target_fps = if view.world.targetFps.is_finite() && view.world.targetFps >= 0.0 {
        view.world.targetFps as u64
    } else {
        0
    };

    ImportScenePayload {
        scene: "2D".to_string(),
        world: ImportSceneWorld {
            world_width: view.world.worldWidth,
            world_height: view.world.worldHeight,
            grid_visible: view.world.gridVisible,
            grid_cell_size: view.world.gridCellSize,
            gravity: Some(
                view.world
                    .gravity
                    .unwrap_or(rai_engine_core::DEFAULT_GRAVITY_MAGNITUDE),
            ),
            target_fps,
        },
        background_path: view.backgroundPath.clone(),
        camera2d: camera,
        sprites: view
            .sprites
            .iter()
            .map(|s| ImportSceneSprite {
                path: s.path.clone(),
                name: s.name.clone(),
            })
            .collect(),
        entities: {
            let mut out: Vec<ImportSceneEntity> = view
                .entities
                .iter()
                .map(|e| build_import_scene_entity(e, blueprints, false))
                .collect();
            if let Some(player) = view.player.as_ref() {
                out.push(build_import_scene_entity(player, blueprints, true));
            }
            out
        },
    }
}

pub(in crate::engine2d::engine) fn load_project_asset_stores(
    state: &mut State,
    project: &ProjectSaveData,
) {
    for sound in &project.sounds {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadSound {
            path: sound.path.clone(),
            name: sound.name.clone(),
        }));
    }
    for font in &project.fonts {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadFont {
            path: font.path.clone(),
            name: font.name.clone(),
        }));
    }
    for bg in &project.backgrounds {
        state.handle_command(EngineCommand::Common(
            EngineCommandCommon::LoadBackgroundAsset {
                path: bg.path.clone(),
                name: bg.name.clone(),
            },
        ));
    }
    for img in &project.hud_images {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadHudImage {
            path: img.path.clone(),
            name: img.name.clone(),
        }));
    }
}

pub(in crate::engine2d::engine) fn import_player_ui_from_project(
    state: &mut State,
    project: &ProjectSaveData,
) {
    state.import_player_ui_text_boxes_from_save(&project.player_ui_text_boxes);
    state.import_player_ui_buttons_from_save(&project.player_ui_buttons);
    state.import_player_ui_images_from_save(&project.player_ui_images);
    state.import_player_ui_objects_from_save(&project.player_ui_objects);
    state.import_player_ui_text_inputs_from_save(&project.player_ui_text_inputs);
    state.import_player_ui_ranges_from_save(&project.player_ui_ranges);
    state.import_player_ui_selects_from_save(&project.player_ui_selects);
    state.import_player_ui_radios_from_save(&project.player_ui_radios);
    state.import_player_ui_life_bars_from_save(&project.player_ui_life_bars);
    let initial_screen = project
        .playerUiScreens
        .iter()
        .find(|screen| screen.active)
        .or_else(|| project.playerUiScreens.first())
        .map(|screen| screen.id.as_str());
    state.load_player_life(
        project.player_life,
        initial_screen,
        &project.player_ui_life_bars,
    );
    state.import_ui_menus_from_save(&project.menuUiScreens);
    state.ensure_default_player_ui();
    let player_screens: Vec<PlayerUiScreenInfo> = if project.playerUiScreens.is_empty() {
        crate::engine2d::config_2d::player_ui::defaults::default_2d_project_ui_screens_info()
    } else {
        project
            .playerUiScreens
            .iter()
            .map(|s| PlayerUiScreenInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                active: s.active,
                enabled: s.enabled,
                script_rhai: s.script_rhai.clone(),
                open_key: s.open_key.clone(),
            })
            .collect()
    };
    state.sync_player_ui_screens(&player_screens);
}

pub(in crate::engine2d::engine) fn log_load_step(
    total: Instant,
    step: &mut Instant,
    message: &str,
) {
    let step_ms = step.elapsed().as_millis() as u64;
    let total_ms = total.elapsed().as_millis() as u64;
    send_load_progress(message, Some(step_ms), Some(total_ms));
    *step = Instant::now();
}

pub(in crate::engine2d::engine) fn apply_loaded_proyect_2d(
    state: &mut State,
    project: &ProjectSaveData,
    extract_dir: &Path,
    load_started_at: Instant,
    step_started: &mut Instant,
) -> Result<ActiveSaveView, String> {
    let view = pick_active_save_view(project)?;
    state.load_i18n_config(extract_dir, Some(&project.i18n))?;

    load_project_asset_stores(state, project);
    // Sin línea propia: las bibliotecas forman parte de la carga del mundo.
    *step_started = Instant::now();

    if !view.entities.is_empty() || view.player.is_some() {
        // Los elementos del mundo se cargan en bloque: una sola línea de
        // progreso en vez de una por asset, escenario, colisionador o área.
        send_load_progress("Cargando elementos de demostración", None, None);
        let payload = build_import_scene_payload(&view, &project.blueprints);
        state.import_scene(payload);
        let total = view.entities.len() + usize::from(view.player.is_some());
        log_load_step(
            load_started_at,
            step_started,
            &format!("Escena importada ({total} entidades)"),
        );
        import_player_ui_from_project(state, project);
        return Ok(view);
    }

    // Proyecto vacío: el mundo se configura en bloque, sin logs por ajuste.
    state.suppress_scene_setup_logs = true;
    state.handle_command(EngineCommand::Common(EngineCommandCommon::SetWorldSize {
        width: view.world.worldWidth,
        height: view.world.worldHeight,
        depth: None,
    }));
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

    if let Some(camera) = &view.camera2d {
        state.handle_command(EngineCommand::Only2d(EngineCommand2dOnly::SetCamera2d {
            x: camera.x,
            y: camera.y,
            half_h: camera.halfH,
        }));
    }

    for sprite in &view.sprites {
        state.handle_command(EngineCommand::Common(EngineCommandCommon::LoadSprite {
            path: sprite.path.clone(),
            name: sprite.name.clone(),
        }));
    }

    if let Some(path) = view
        .backgroundPath
        .as_ref()
        .filter(|p| !p.trim().is_empty())
    {
        state.handle_command(EngineCommand::Only2d(EngineCommand2dOnly::LoadBackground {
            path: path.clone(),
        }));
    }

    import_player_ui_from_project(state, project);

    state.suppress_scene_setup_logs = false;
    log_load_step(load_started_at, step_started, "Proyecto 2D vacío listo");
    Ok(view)
}

pub(in crate::engine2d::engine) fn send_project_loaded_2d(
    state: &State,
    project: &ProjectSaveData,
    view: &ActiveSaveView,
) {
    let scenes: Vec<ProjectLoaded2dSceneTab> = if project.scenes.is_empty() {
        vec![ProjectLoaded2dSceneTab {
            id: view.sceneId,
            name: view.sceneName.clone(),
        }]
    } else {
        project
            .scenes
            .iter()
            .map(|s| ProjectLoaded2dSceneTab {
                id: s.id,
                name: s.name.clone(),
            })
            .collect()
    };

    let world = ProjectLoaded2dWorld {
        worldWidth: view.world.worldWidth,
        worldHeight: view.world.worldHeight,
        worldDepth: view.world.worldDepth,
        gridVisible: view.world.gridVisible,
        gridCellSize: view.world.gridCellSize,
        gravity: view.world.gravity,
        targetFps: view.world.targetFps,
    };

    let camera2d = view.camera2d.as_ref().map(|c| ProjectLoaded2dCamera2d {
        x: c.x,
        y: c.y,
        halfH: c.halfH,
    });

    let blueprints =
        serde_json::to_value(&project.blueprints).unwrap_or(serde_json::Value::Array(vec![]));

    send_project_loaded_2d_event(&ProjectLoaded2dEvent {
        event: "project_loaded_2d",
        activeSceneId: view.sceneId,
        sceneName: view.sceneName.clone(),
        entityCount: view.entities.len() as u32,
        scenes,
        activeLanguage: state.i18n.active_language().to_string(),
        formattingLocale: state.i18n.formatting_locale().to_string(),
        sprites: view
            .sprites
            .iter()
            .map(|s| ImportSceneSprite {
                path: s.path.clone(),
                name: s.name.clone(),
            })
            .collect(),
        sounds: project
            .sounds
            .iter()
            .map(|s| ImportSceneSprite {
                path: s.path.clone(),
                name: s.name.clone(),
            })
            .collect(),
        fonts: project
            .fonts
            .iter()
            .map(|f| ImportSceneSprite {
                path: f.path.clone(),
                name: f.name.clone(),
            })
            .collect(),
        backgrounds: project
            .backgrounds
            .iter()
            .map(|b| ImportSceneSprite {
                path: b.path.clone(),
                name: b.name.clone(),
            })
            .collect(),
        hudImages: state
            .hud_image_store
            .iter()
            .map(|(path, meta)| HudImageInfo {
                path: path.clone(),
                name: meta.name.clone(),
                width: meta.width_px,
                height: meta.height_px,
            })
            .collect(),
        playerUiScreens: if project.playerUiScreens.is_empty() {
            crate::engine2d::config_2d::player_ui::defaults::default_2d_project_ui_screens_info()
        } else {
            project
                .playerUiScreens
                .iter()
                .map(|s| PlayerUiScreenInfo {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    active: s.active,
                    enabled: s.enabled,
                    script_rhai: s.script_rhai.clone(),
                    open_key: s.open_key.clone(),
                })
                .collect()
        },
        menuUiScreens: project.menuUiScreens.clone(),
        blueprints,
        world,
        backgroundPath: view.backgroundPath.clone(),
        camera2d,
    });
}
