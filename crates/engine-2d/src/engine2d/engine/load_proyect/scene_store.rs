use super::manifest::{
    ActiveSaveView, NamedPath, ProjectSaveData, SavedCamera2d, SavedEntity, SavedScene,
    SavedWorldConfig,
};
use crate::engine2d::ipc::SaveSceneSnapshotPayload;

pub(in crate::engine2d::engine) fn saved_scene_from_active_view(
    view: &ActiveSaveView,
) -> SavedScene {
    SavedScene {
        id: view.sceneId,
        name: view.sceneName.clone(),
        world: view.world.clone(),
        backgroundPath: view.backgroundPath.clone(),
        entities: view.entities.clone(),
        player: view.player.clone(),
        camera2d: view.camera2d.clone(),
        sprites: view.sprites.clone(),
    }
}

fn snapshot_world_to_saved(world: &crate::engine2d::ipc::SaveWorldSnapshot) -> SavedWorldConfig {
    SavedWorldConfig {
        worldWidth: world.world_width,
        worldHeight: world.world_height,
        worldDepth: if world.world_depth.abs() > f32::EPSILON {
            Some(world.world_depth)
        } else {
            None
        },
        gridVisible: world.grid_visible,
        gridCellSize: world.grid_cell_size,
        gravity: Some(world.gravity),
        targetFps: world.target_fps as f64,
    }
}

fn snapshot_camera_to_saved(cam: &crate::engine2d::ipc::SaveCamera2dSnapshot) -> SavedCamera2d {
    SavedCamera2d {
        x: cam.x,
        y: cam.y,
        halfH: cam.half_h,
    }
}

fn snapshot_entity_to_saved(entity: &crate::engine2d::ipc::SaveEntitySnapshot) -> SavedEntity {
    SavedEntity {
        id: entity.id,
        name: entity.name.clone(),
        path: entity.path.clone(),
        kind: entity.kind.clone(),
        position: entity.position,
        rotation: Some(entity.rotation),
        scale: entity.scale,
        physics_enabled: entity.physics_enabled,
        physics_type: entity.physics_type.clone(),
        points: entity.points,
        animations: entity.animations.as_ref().map(|list| {
            list.iter()
                .map(|a| super::manifest::SavedAnimation {
                    name: a.name.clone(),
                    fps: a.fps,
                    r#loop: a.loop_,
                    is_default: a.is_default,
                    facing_right: a.facing_right,
                    logical_w: a.logical_w,
                    logical_h: a.logical_h,
                    audio_path: a.audio_path.clone(),
                    frames: a
                        .frames
                        .iter()
                        .map(|f| super::manifest::SavedAnimationFrame {
                            path: f.path.clone(),
                            pivot_x: f.pivot_x,
                            pivot_y: f.pivot_y,
                            src_x: f.src_x,
                            src_y: f.src_y,
                            src_w: f.src_w,
                            src_h: f.src_h,
                        })
                        .collect(),
                    scripts: if a.scripts.is_empty() {
                        None
                    } else {
                        Some(
                            a.scripts
                                .iter()
                                .map(|s| super::manifest::SavedScript {
                                    name: s.name.clone(),
                                    source: s.source.clone(),
                                })
                                .collect(),
                        )
                    },
                    is_cancelable: a.is_cancelable,
                    selection_mode: None,
                    grid_size: None,
                    cell_offset_x: None,
                    cell_offset_y: None,
                    embedded_in_model: None,
                    root_motion: a.root_motion,
                })
                .collect()
        }),
        scripts: entity.scripts.as_ref().map(|list| {
            list.iter()
                .map(|s| super::manifest::SavedScript {
                    name: s.name.clone(),
                    source: s.source.clone(),
                })
                .collect()
        }),
        control_bindings: entity.control_bindings.as_ref().map(|b| {
            super::manifest::SavedControlBindings {
                keyboard_mouse: b
                    .keyboard_mouse
                    .iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            super::manifest::SavedScript {
                                name: v.name.clone(),
                                source: v.source.clone(),
                            },
                        )
                    })
                    .collect(),
                gamepad: b
                    .gamepad
                    .iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            super::manifest::SavedScript {
                                name: v.name.clone(),
                                source: v.source.clone(),
                            },
                        )
                    })
                    .collect(),
            }
        }),
        blueprint_id: None,
        projectile: entity.projectile.clone(),
        hardness: entity.hardness,
    }
}

pub(in crate::engine2d::engine) fn saved_scene_from_snapshot_payload(
    snapshot: &SaveSceneSnapshotPayload,
    scene_id: u32,
    scene_name: &str,
) -> SavedScene {
    SavedScene {
        id: scene_id,
        name: scene_name.to_string(),
        world: snapshot_world_to_saved(&snapshot.world),
        backgroundPath: snapshot.background_path.clone(),
        entities: snapshot
            .entities
            .iter()
            .map(snapshot_entity_to_saved)
            .collect(),
        player: snapshot.player.as_ref().map(snapshot_entity_to_saved),
        camera2d: snapshot.camera2d.as_ref().map(snapshot_camera_to_saved),
        sprites: snapshot
            .sprites
            .iter()
            .map(|s| NamedPath {
                name: s.name.clone(),
                path: s.path.clone(),
            })
            .collect(),
    }
}

pub(in crate::engine2d::engine) fn build_empty_saved_scene(id: u32, name: &str) -> SavedScene {
    SavedScene {
        id,
        name: name.to_string(),
        world: SavedWorldConfig {
            worldWidth: 50.0,
            worldHeight: 30.0,
            worldDepth: None,
            gridVisible: true,
            gridCellSize: 1.0,
            gravity: Some(rai_engine_core::DEFAULT_GRAVITY_MAGNITUDE),
            targetFps: 0.0,
        },
        backgroundPath: None,
        entities: Vec::new(),
        player: None,
        camera2d: Some(SavedCamera2d {
            x: 0.0,
            y: 0.0,
            halfH: 15.0,
        }),
        sprites: Vec::new(),
    }
}

pub(in crate::engine2d::engine) fn build_minimal_project_from_store(
    store: &crate::engine2d::engine::editor_scenes::EditorSceneStore,
) -> ProjectSaveData {
    let mut scenes: Vec<SavedScene> = store
        .records
        .values()
        .map(|r| r.committed.clone().unwrap_or_else(|| r.baseline.clone()))
        .collect();
    scenes.sort_by_key(|s| s.id);
    let active = scenes
        .iter()
        .find(|s| s.id == store.active_scene_id)
        .or_else(|| scenes.first());
    let (world, background_path, entities, player, camera2d, sprites) = if let Some(scene) = active
    {
        (
            Some(scene.world.clone()),
            scene.backgroundPath.clone(),
            scene.entities.clone(),
            scene.player.clone(),
            scene.camera2d.clone(),
            scene.sprites.clone(),
        )
    } else {
        (None, None, Vec::new(), None, None, Vec::new())
    };

    ProjectSaveData {
        r#type: "2D".to_string(),
        gameStyle: store.game_style.clone(),
        activeSceneId: Some(store.active_scene_id),
        world,
        backgroundPath: background_path,
        entities,
        player,
        camera2d,
        sprites,
        sounds: Vec::new(),
        fonts: Vec::new(),
        backgrounds: Vec::new(),
        scenes,
        blueprints: Vec::new(),
        i18n: rai_engine_core::i18n::I18nConfig::default(),
        playerUiScreens: Vec::new(),
        menuUiScreens: Vec::new(),
        player_ui_text_boxes: Vec::new(),
        player_ui_buttons: Vec::new(),
        player_ui_images: Vec::new(),
        player_ui_objects: Vec::new(),
        player_ui_text_inputs: Vec::new(),
        player_ui_ranges: Vec::new(),
        player_ui_selects: Vec::new(),
        player_ui_radios: Vec::new(),
        player_ui_life_bars: Vec::new(),
        ui_selections: Vec::new(),
        beltUiScreens: Vec::new(),
        lifeUiScreens: Vec::new(),
        player_life: None,
        hud_images: Vec::new(),
    }
}

pub(in crate::engine2d::engine) fn active_view_from_saved_scene(
    scene: &SavedScene,
) -> ActiveSaveView {
    ActiveSaveView {
        world: scene.world.clone(),
        backgroundPath: scene.backgroundPath.clone(),
        entities: scene.entities.clone(),
        player: scene.player.clone(),
        camera2d: scene.camera2d.clone(),
        sprites: scene.sprites.clone(),
        sceneId: scene.id,
        sceneName: scene.name.clone(),
    }
}

pub(in crate::engine2d::engine) fn apply_saved_scene(
    state: &mut crate::engine2d::engine::State,
    scene: &SavedScene,
) {
    let view = active_view_from_saved_scene(scene);
    let payload = super::import::build_import_scene_payload(&view, &[]);
    state.import_scene(payload);
}
