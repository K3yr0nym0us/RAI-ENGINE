use std::collections::HashMap;

use super::State;
use super::load_proyect::load_project_from_extract_dir;
use super::load_proyect::manifest::{ActiveSaveView, ProjectSaveData, SavedScene};
use super::load_proyect::scene_store;
use crate::engine2d::ipc::{
    EditorSceneListItem, EngineEvent, HudImageInfo, ImportSceneSprite, PlayerUiScreenInfo,
    ProjectLoaded2dCamera2d, ProjectLoaded2dEvent, ProjectLoaded2dSceneTab, ProjectLoaded2dWorld,
    send_event, send_project_load_2d_complete_event, send_project_loaded_2d_event,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineKind {
    BootTemplate,
    SavedManifest,
}

#[derive(Debug, Clone)]
pub struct EditorSceneRecord {
    #[allow(dead_code)]
    pub id: u32,
    pub name: String,
    #[allow(dead_code)]
    pub baseline_kind: BaselineKind,
    pub(in crate::engine2d::engine) baseline: SavedScene,
    pub(in crate::engine2d::engine) committed: Option<SavedScene>,
}

#[derive(Debug, Default)]
pub struct EditorSceneStore {
    pub records: HashMap<u32, EditorSceneRecord>,
    pub active_scene_id: u32,
    pub next_scene_id: u32,
    pub extract_dir: Option<String>,
    pub project_saved_once: bool,
    pub game_style: String,
}

impl EditorSceneStore {
    pub fn new() -> Self {
        Self {
            active_scene_id: 1,
            next_scene_id: 2,
            game_style: "side".to_string(),
            ..Default::default()
        }
    }

    pub fn list_items(&self, active_scene_has_undo: bool) -> Vec<EditorSceneListItem> {
        let mut ids: Vec<u32> = self.records.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter()
            .map(|id| {
                let rec = &self.records[&id];
                EditorSceneListItem {
                    id,
                    name: rec.name.clone(),
                    dirty: id == self.active_scene_id && active_scene_has_undo,
                }
            })
            .collect()
    }
}

impl EditorSceneStore {
    /// Manifest-shaped content of every non-active scene. `untouched` marks the
    /// ones loaded from disk and never visited, for which the editor may hold a
    /// richer copy of the original manifest entry.
    pub fn other_scenes_for_save(&self) -> Vec<serde_json::Value> {
        let mut ids: Vec<u32> = self.records.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter()
            .filter(|id| *id != self.active_scene_id)
            .filter_map(|id| {
                let record = &self.records[&id];
                let untouched = record.committed.is_none()
                    && record.baseline_kind == BaselineKind::SavedManifest;
                let scene = record.committed.as_ref().unwrap_or(&record.baseline);
                let mut value = serde_json::to_value(scene)
                    .map_err(|error| log::error!("[save] escena {id} no serializable: {error}"))
                    .ok()?;
                if untouched {
                    value["untouched"] = serde_json::Value::Bool(true);
                }
                Some(value)
            })
            .collect()
    }
}

fn send_project_loaded_2d_for_store(
    state: &State,
    project: &ProjectSaveData,
    view: &ActiveSaveView,
    editor_scenes: &[EditorSceneListItem],
) {
    let scenes: Vec<ProjectLoaded2dSceneTab> = if editor_scenes.is_empty() {
        if project.scenes.is_empty() {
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
        }
    } else {
        editor_scenes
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
                    scene_id: s.scene_id,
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

impl State {
    pub fn editor_scene_list_items(&self) -> Vec<EditorSceneListItem> {
        self.editor_scenes.list_items(!self.undo_stack.is_empty())
    }

    pub fn emit_editor_scenes_updated(&self, update_reason: &str) {
        send_event(&EngineEvent::EditorScenesUpdated {
            active_scene_id: self.editor_scenes.active_scene_id,
            scenes: self.editor_scene_list_items(),
            update_reason: update_reason.to_string(),
            demo_entities: 0,
        });
    }

    pub fn sync_editor_scenes_undo_dirty_to_renderer(&self) {
        if self.editor_scenes.records.is_empty() {
            return;
        }
        self.emit_editor_scenes_updated("undo_state");
    }

    pub fn clear_editor_undo_redo(&mut self) {
        if self.undo_stack.is_empty() && self.redo_stack.is_empty() {
            return;
        }
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.is_applying_undo = false;
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub(in crate::engine2d::engine) fn editor_scenes_init_from_boot(&mut self, scene_name: &str) {
        let snapshot = self.build_save_scene_snapshot();
        let scene = scene_store::saved_scene_from_snapshot_payload(&snapshot, 1, scene_name);
        let mut store = EditorSceneStore::new();
        store.records.insert(
            1,
            EditorSceneRecord {
                id: 1,
                name: scene_name.to_string(),
                baseline_kind: BaselineKind::BootTemplate,
                baseline: scene.clone(),
                committed: Some(scene),
            },
        );
        store.active_scene_id = 1;
        store.next_scene_id = 2;
        self.editor_scenes = store;
        self.set_ui_scene(1);
        self.clear_editor_undo_redo();
        self.emit_editor_scenes_updated("boot");
    }

    pub(in crate::engine2d::engine) fn editor_scenes_init_from_project(
        &mut self,
        project: &ProjectSaveData,
        extract_dir: &str,
        active_view: &ActiveSaveView,
    ) {
        let mut store = EditorSceneStore::new();
        store.extract_dir = Some(extract_dir.to_string());
        store.project_saved_once = true;
        store.game_style = project.gameStyle.clone();
        store.active_scene_id = active_view.sceneId;

        if project.scenes.is_empty() {
            let scene = scene_store::saved_scene_from_active_view(active_view);
            let scene_id = scene.id;
            store.records.insert(
                scene_id,
                EditorSceneRecord {
                    id: scene_id,
                    name: scene.name.clone(),
                    baseline_kind: BaselineKind::SavedManifest,
                    baseline: scene.clone(),
                    committed: Some(scene),
                },
            );
            store.next_scene_id = scene_id.saturating_add(1);
        } else {
            let mut max_id = 0u32;
            for s in &project.scenes {
                max_id = max_id.max(s.id);
                store.records.insert(
                    s.id,
                    EditorSceneRecord {
                        id: s.id,
                        name: s.name.clone(),
                        baseline_kind: BaselineKind::SavedManifest,
                        baseline: s.clone(),
                        committed: None,
                    },
                );
            }
            store.next_scene_id = max_id.saturating_add(1);
        }
        self.editor_scenes = store;
        self.sync_active_editor_scene_committed();
        self.emit_editor_scenes_updated("project_loaded");
    }

    pub fn sync_active_editor_scene_committed(&mut self) {
        let active_id = self.editor_scenes.active_scene_id;
        let Some(name) = self
            .editor_scenes
            .records
            .get(&active_id)
            .map(|r| r.name.clone())
        else {
            return;
        };
        let snapshot = self.build_save_scene_snapshot();
        let scene = scene_store::saved_scene_from_snapshot_payload(&snapshot, active_id, &name);
        if let Some(rec) = self.editor_scenes.records.get_mut(&active_id) {
            rec.committed = Some(scene);
        }
    }

    pub fn handle_create_editor_scene(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let id = self.editor_scenes.next_scene_id;
        self.editor_scenes.next_scene_id = id.saturating_add(1);
        let scene_name = trimmed.to_string();
        let baseline = scene_store::build_empty_saved_scene(id, &scene_name);
        self.editor_scenes.records.insert(
            id,
            EditorSceneRecord {
                id,
                name: scene_name.clone(),
                baseline_kind: BaselineKind::BootTemplate,
                baseline: baseline.clone(),
                committed: None,
            },
        );
        send_event(&EngineEvent::EditorSceneCreated {
            id,
            name: scene_name,
            scenes: self.editor_scene_list_items(),
            demo_entities: 0,
        });
    }

    pub fn handle_delete_editor_scene(&mut self, scene_id: u32) {
        if self.editor_scenes.records.len() <= 1 {
            return;
        }
        if !self.editor_scenes.records.contains_key(&scene_id) {
            return;
        }
        let was_active = self.editor_scenes.active_scene_id == scene_id;
        self.editor_scenes.records.remove(&scene_id);
        self.drop_ui_scene(scene_id);
        if was_active {
            let next_id = *self
                .editor_scenes
                .records
                .keys()
                .min()
                .expect("delete: queda al menos una escena");
            self.switch_editor_scene_to(next_id, true);
        } else {
            self.emit_editor_scenes_updated("scene_deleted");
        }
    }

    pub fn handle_switch_editor_scene(&mut self, target_id: u32) {
        self.switch_editor_scene_to(target_id, false);
    }

    fn switch_editor_scene_to(&mut self, target_id: u32, skip_dirty_check: bool) {
        if target_id == self.editor_scenes.active_scene_id {
            return;
        }
        if !self.editor_scenes.records.contains_key(&target_id) {
            log::warn!("[editor_scenes][2d] switch: escena {target_id} no existe");
            return;
        }

        let current_id = self.editor_scenes.active_scene_id;
        if !skip_dirty_check && !self.undo_stack.is_empty() {
            send_event(&EngineEvent::EditorSceneSwitchBlocked {
                reason: "unsaved_changes".to_string(),
                active_scene_id: current_id,
                target_scene_id: target_id,
            });
            return;
        }

        if let Some(current_name) = self
            .editor_scenes
            .records
            .get(&current_id)
            .map(|record| record.name.clone())
        {
            let snapshot = self.build_save_scene_snapshot();
            let current_scene = scene_store::saved_scene_from_snapshot_payload(
                &snapshot,
                current_id,
                &current_name,
            );
            if let Some(record) = self.editor_scenes.records.get_mut(&current_id) {
                record.committed = Some(current_scene);
            }
        }

        let target_scene = {
            let rec = &self.editor_scenes.records[&target_id];
            rec.committed
                .clone()
                .unwrap_or_else(|| rec.baseline.clone())
        };

        let project = if let Some(ref dir) = self.editor_scenes.extract_dir.clone() {
            match load_project_from_extract_dir(dir) {
                Ok(p) => p,
                Err(e) => {
                    log::error!("[editor_scenes][2d] switch: {e}");
                    return;
                }
            }
        } else {
            scene_store::build_minimal_project_from_store(&self.editor_scenes)
        };

        scene_store::apply_saved_scene(self, &target_scene);
        self.editor_scenes.active_scene_id = target_id;
        self.set_ui_scene(target_id);
        if let Some(rec) = self.editor_scenes.records.get_mut(&target_id) {
            if rec.committed.is_none() {
                rec.committed = Some(target_scene.clone());
            }
            // Keep name in sync if record exists.
            let _ = rec;
        }
        let view = scene_store::active_view_from_saved_scene(&target_scene);
        let editor_tabs = self.editor_scene_list_items();
        send_project_loaded_2d_for_store(self, &project, &view, &editor_tabs);
        send_project_load_2d_complete_event();
        self.clear_editor_undo_redo();
        send_event(&EngineEvent::EditorSceneSwitched {
            active_scene_id: target_id,
            scenes: self.editor_scene_list_items(),
            demo_entities: 0,
        });
    }

    pub fn handle_notify_project_saved(&mut self, extract_dir: &str) {
        match load_project_from_extract_dir(extract_dir) {
            Ok(project) => {
                self.editor_scenes.extract_dir = Some(extract_dir.to_string());
                self.editor_scenes.project_saved_once = true;
                self.editor_scenes.game_style = project.gameStyle.clone();
                if project.scenes.is_empty() {
                    if let Some(active) = project.activeSceneId {
                        self.editor_scenes.active_scene_id = active;
                    }
                } else {
                    let previous = std::mem::take(&mut self.editor_scenes.records);
                    let mut max_id = 0u32;
                    for scene in &project.scenes {
                        max_id = max_id.max(scene.id);
                        // Keep the live capture: the reloaded manifest has
                        // unresolved asset paths.
                        let committed = previous.get(&scene.id).and_then(|r| r.committed.clone());
                        self.editor_scenes.records.insert(
                            scene.id,
                            EditorSceneRecord {
                                id: scene.id,
                                name: scene.name.clone(),
                                baseline_kind: BaselineKind::SavedManifest,
                                baseline: scene.clone(),
                                committed,
                            },
                        );
                    }
                    self.editor_scenes.next_scene_id = self
                        .editor_scenes
                        .next_scene_id
                        .max(max_id.saturating_add(1));
                    if let Some(active) = project.activeSceneId {
                        self.editor_scenes.active_scene_id = active;
                    }
                }
                self.clear_editor_undo_redo();
                self.emit_editor_scenes_updated("project_saved");
            }
            Err(e) => log::error!("[editor_scenes][2d] notify_project_saved: {e}"),
        }
    }
}
