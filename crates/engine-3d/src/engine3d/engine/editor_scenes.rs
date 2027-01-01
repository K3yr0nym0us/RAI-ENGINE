//! Registro de escenas del editor 3D, baselines y cambio de escena activa (bloqueo si hay undo pendiente).

use std::collections::HashMap;

use super::State;
use super::load_proyect::{self, ActiveSaveView, ProjectSaveData, SavedScene};
use crate::engine3d::ipc::{EditorSceneListItem, EngineEvent, send_event};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineKind {
    FpBootTemplate,
    FpPlaceholder,
    SavedManifest,
}

#[derive(Debug, Clone)]
pub struct EditorSceneRecord {
    #[allow(dead_code)]
    pub id: u32,
    pub name: String,
    #[allow(dead_code)]
    pub baseline_kind: BaselineKind,
    pub baseline: SavedScene,
    pub committed: Option<SavedScene>,
}

#[derive(Debug, Default)]
pub struct EditorSceneStore {
    pub records: HashMap<u32, EditorSceneRecord>,
    pub active_scene_id: u32,
    pub next_scene_id: u32,
    pub extract_dir: Option<String>,
    pub project_saved_once: bool,
    pub game_style: String,
    pub cached_project: Option<ProjectSaveData>,
}

impl EditorSceneStore {
    pub fn new() -> Self {
        Self {
            active_scene_id: 1,
            next_scene_id: 2,
            // Modo de cámara por defecto en proyectos 3D nuevos (manifest.gameStyle).
            game_style: "first-person".to_string(),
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
                    .map_err(|error| {
                        log::error!(
                            "[save] escena {id} no serializable: {}",
                            rai_engine_core::logging::short_value(&error.to_string(), 120)
                        )
                    })
                    .ok()?;
                if untouched {
                    value["untouched"] = serde_json::Value::Bool(true);
                }
                Some(value)
            })
            .collect()
    }
}

impl State {
    pub fn editor_scene_list_items(&self) -> Vec<EditorSceneListItem> {
        self.editor_scenes.list_items(self.undo_stack.is_dirty())
    }

    pub fn emit_editor_scenes_updated(&self, update_reason: &str) {
        send_event(&EngineEvent::EditorScenesUpdated {
            active_scene_id: self.editor_scenes.active_scene_id,
            scenes: self.editor_scene_list_items(),
            update_reason: update_reason.to_string(),
            demo_entities: self.demo_editor_entity_count(),
        });
    }

    /// Refresca el contador de elementos DEMO (botón «Limpiar escena») sin
    /// tocar la lista cuando el proyecto no usa escenas de editor.
    pub fn emit_scene_demo_count(&self) {
        if self.editor_scenes.records.is_empty() {
            return;
        }
        self.emit_editor_scenes_updated("scene_content");
    }

    /// Elementos DEMO de la escena activa (cajas, esfera de física, pruebas de
    /// reflejos/materiales). El editor muestra «Limpiar escena» mientras queden.
    pub fn demo_editor_entity_count(&self) -> u32 {
        let entities = self
            .save_registry
            .meta
            .values()
            .filter(|meta| crate::engine3d::entity_save_meta::is_demo_entity_path(&meta.path))
            .count();
        (entities + self.particles.demo_showcase_count()) as u32
    }

    /// Refresca `dirty` de la escena activa en el renderer (marcador guardado del historial).
    pub fn sync_editor_scenes_undo_dirty_to_renderer(&self) {
        if self.editor_scenes.records.is_empty() {
            return;
        }
        self.emit_editor_scenes_updated("undo_state");
    }

    pub fn editor_scenes_init_from_boot(&mut self, scene_name: &str) {
        let snapshot = self.build_save_scene_snapshot();
        let scene = load_proyect::saved_scene_from_snapshot_payload(&snapshot, 1, scene_name);
        let mut store = EditorSceneStore::new();
        store.records.insert(
            1,
            EditorSceneRecord {
                id: 1,
                name: scene_name.to_string(),
                baseline_kind: BaselineKind::FpBootTemplate,
                baseline: scene.clone(),
                committed: Some(scene),
            },
        );
        store.active_scene_id = 1;
        store.next_scene_id = 2;
        self.editor_scenes = store;
        self.drop_play_reset();
        self.set_ui_scene(1);
        self.clear_editor_undo_redo();
        self.emit_editor_scenes_updated("boot");
    }

    pub fn editor_scenes_init_from_project(
        &mut self,
        project: &ProjectSaveData,
        extract_dir: &str,
        active_view: &ActiveSaveView,
    ) {
        let mut store = EditorSceneStore::new();
        store.extract_dir = Some(extract_dir.to_string());
        store.project_saved_once = true;
        store.game_style = project.gameStyle.clone();
        store.cached_project = Some(project.clone());
        store.active_scene_id = active_view.sceneId;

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
        self.editor_scenes = store;
        self.drop_play_reset();
        self.play_scenes = Default::default();
        self.sync_active_editor_scene_committed();
    }

    /// Alinea `committed` de la escena activa con el mundo actual del motor (post-carga).
    pub fn sync_active_editor_scene_committed(&mut self) {
        let active_id = self.editor_scenes.active_scene_id;
        let name = self
            .editor_scenes
            .records
            .get(&active_id)
            .map(|r| r.name.clone())
            .unwrap_or_default();
        let snapshot = self.build_save_scene_snapshot();
        let scene = load_proyect::saved_scene_from_snapshot_payload(&snapshot, active_id, &name);
        if let Some(rec) = self.editor_scenes.records.get_mut(&active_id) {
            rec.committed = Some(scene);
        }
    }

    pub fn handle_create_editor_scene(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        // The level being played must come back as it was.
        if self.preview_playing {
            send_event(&EngineEvent::Error {
                message: "Stop play before creating a scene".to_string(),
            });
            return;
        }
        let id = self.editor_scenes.next_scene_id;
        self.editor_scenes.next_scene_id = id.saturating_add(1);
        let scene_name = trimmed.to_string();
        let baseline = load_proyect::build_fp_placeholder_saved_scene(id, &scene_name);
        self.editor_scenes.records.insert(
            id,
            EditorSceneRecord {
                id,
                name: scene_name.clone(),
                baseline_kind: BaselineKind::FpPlaceholder,
                baseline: baseline.clone(),
                committed: None,
            },
        );
        send_event(&EngineEvent::EditorSceneCreated {
            id,
            name: scene_name,
            scenes: self.editor_scene_list_items(),
            demo_entities: self.demo_editor_entity_count(),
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
        // Stop needs the edited scene if the game has moved to another one.
        if self.preview_playing && (was_active || self.play_scenes.has_left_edited_scene()) {
            send_event(&EngineEvent::Error {
                message: "Stop play before deleting a scene".to_string(),
            });
            return;
        }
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

    pub fn handle_switch_editor_scene(&mut self, target_id: u32, discard_changes: bool) {
        self.switch_editor_scene_to(target_id, discard_changes);
    }

    /// With `discard_changes` the active scene keeps its last committed state.
    fn switch_editor_scene_to(&mut self, target_id: u32, discard_changes: bool) {
        if target_id == self.editor_scenes.active_scene_id {
            return;
        }
        if !self.editor_scenes.records.contains_key(&target_id) {
            log::warn!("[editor_scenes] switch: escena {target_id} no existe");
            return;
        }
        // The running game would be captured as the scene's content.
        if self.preview_playing {
            send_event(&EngineEvent::Error {
                message: "Stop play before switching scenes".to_string(),
            });
            return;
        }

        let current_id = self.editor_scenes.active_scene_id;

        if !discard_changes && self.undo_stack.is_dirty() {
            send_event(&EngineEvent::EditorSceneSwitchBlocked {
                reason: "unsaved_changes".to_string(),
                active_scene_id: current_id,
                target_scene_id: target_id,
            });
            return;
        }

        // La escena actual puede haber sido eliminada (borrar la activa): en ese
        // caso no hay snapshot que capturar, solo aplicamos la escena destino.
        if !discard_changes
            && let Some(current_name) = self
                .editor_scenes
                .records
                .get(&current_id)
                .map(|record| record.name.clone())
        {
            let snapshot = self.build_save_scene_snapshot();
            let current_scene = load_proyect::saved_scene_from_snapshot_payload(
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

        self.show_editor_scene(target_id, target_scene, None);
    }

    /// Puts a scene on screen; `purged` is a texture its world must not use.
    pub(crate) fn show_editor_scene(
        &mut self,
        target_id: u32,
        target_scene: SavedScene,
        purged: Option<&str>,
    ) {
        self.show_editor_scene_with_world(target_id, target_scene, purged, None);
    }

    /// `world_from` supplies the generated world; without it the current one
    /// stays.
    pub(crate) fn show_editor_scene_with_world(
        &mut self,
        target_id: u32,
        target_scene: SavedScene,
        purged: Option<&str>,
        world_from: Option<&ProjectSaveData>,
    ) {
        self.cancel_glb_export();
        self.cancel_fuse_entities();
        self.cancel_cut_entities();
        self.drop_play_reset();
        let project = if let Some(p) = self.editor_scenes.cached_project.clone() {
            p
        } else if let Some(ref dir) = self.editor_scenes.extract_dir.clone() {
            match load_proyect::load_project_from_extract_dir(dir) {
                Ok(p) => {
                    self.editor_scenes.cached_project = Some(p.clone());
                    p
                }
                Err(e) => {
                    log::error!("[editor_scenes] switch: {e}");
                    return;
                }
            }
        } else {
            let scenes: Vec<SavedScene> = self
                .editor_scenes
                .records
                .values()
                .map(|r| r.committed.clone().unwrap_or_else(|| r.baseline.clone()))
                .collect();
            load_proyect::build_minimal_project_from_store(&self.editor_scenes.game_style, &scenes)
        };

        // The world belongs to the project: a removed one must not come back
        // from the last save.
        let mut project = project;
        project.worldGen3d = match world_from {
            Some(source) => source.worldGen3d.clone(),
            None => self.build_save_scene_snapshot().world_gen_3d,
        };
        if let (Some(folder), Some(world)) = (purged, &mut project.worldGen3d) {
            rai_engine_core::texture_refs::scrub(world, folder);
        }

        // Entity scripts belong to the scene being left; the target reloads its own.
        self.script_engine.clear_entity_scripts();
        match load_proyect::apply_editor_scene_switch(self, &project, &target_scene) {
            Ok(view) => {
                self.editor_scenes.active_scene_id = target_id;
                self.set_ui_scene(target_id);
                if let Some(r) = self.editor_scenes.records.get_mut(&target_id)
                    && r.committed.is_none()
                {
                    r.committed = Some(load_proyect::saved_scene_from_active_view(&view));
                    // Initial framing of a scene nobody has opened yet.
                    if r.baseline_kind == BaselineKind::FpPlaceholder {
                        self.frame_new_editor_scene();
                    }
                }
                self.clear_editor_undo_redo();
                self.when_scene_ready(move |state| {
                    let editor_tabs = state.editor_scene_list_items();
                    load_proyect::send_project_loaded_3d_with_editor_scenes(
                        &project,
                        &view,
                        &editor_tabs,
                        state.i18n.active_language().to_string(),
                        state.i18n.formatting_locale().to_string(),
                    );
                    send_project_load_3d_complete_event();
                    send_event(&EngineEvent::EditorSceneSwitched {
                        active_scene_id: target_id,
                        scenes: state.editor_scene_list_items(),
                        demo_entities: state.demo_editor_entity_count(),
                    });
                    // Selectors filter by scene: refresh `available_in_scene`.
                    state.send_models_list();
                });
            }
            Err(err) => log::error!("[editor_scenes] switch apply: {err}"),
        }
    }

    pub fn handle_notify_project_saved(&mut self, extract_dir: &str) {
        match load_proyect::load_project_from_extract_dir(extract_dir) {
            Ok(project) => {
                self.editor_scenes.extract_dir = Some(extract_dir.to_string());
                self.editor_scenes.project_saved_once = true;
                self.editor_scenes.cached_project = Some(project.clone());
                self.editor_scenes.game_style = project.gameStyle.clone();
                let active_id = self.editor_scenes.active_scene_id;
                for scene in &project.scenes {
                    // Discarding returns to what was just saved.
                    let committed = if scene.id == active_id {
                        Some(scene.clone())
                    } else {
                        self.editor_scenes
                            .records
                            .get(&scene.id)
                            .and_then(|r| r.committed.clone())
                    };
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
                // Keep undo/redo usable: only the snapshot state becomes clean.
                self.undo_stack.commit_pending_save();
                self.emit_editor_scenes_updated("project_saved");
            }
            Err(e) => log::error!(
                "[editor_scenes] notify_project_saved: {}",
                rai_engine_core::logging::short_value(&e, 120)
            ),
        }
    }
}

use crate::engine3d::ipc::send_project_load_3d_complete_event;
