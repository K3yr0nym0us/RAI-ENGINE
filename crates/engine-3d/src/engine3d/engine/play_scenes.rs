//! Running levels during Play: restart the current one, or load another one by
//! name keeping variables, inventory and life. Stop returns to the edited scene.

use std::collections::HashMap;

use rai_engine_core::player_ui::PlayerLife;
use rai_engine_core::scripting::GameState;

use super::State;
use super::load_proyect::{self, ProjectSaveData, SavedScene};
use super::undo_history::UndoStack;
use crate::engine3d::config_3d::footsteps::FootstepEntityConfigs;
use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};

#[derive(Default)]
pub struct PlayScenes {
    /// Scene script sources by scene id, newer than the ones on disk.
    pub scripts: HashMap<u32, String>,
    /// A script asked to restart the level.
    pub restart_requested: bool,
    /// Scene id a script asked to load.
    pub requested: Option<u32>,
    /// Set once play left the edited scene.
    origin: Option<Box<Origin>>,
    /// What the player had when the running scene was entered.
    entry: Option<(GameState, PlayerLife)>,
    /// Play is stopping only to start again.
    replaying: bool,
    /// The edited scene as it was before the first play not reset yet.
    reset: Option<Box<Origin>>,
    /// Set once a play session left something to reset.
    reset_ready: bool,
}

impl PlayScenes {
    pub(crate) fn replaying(&self) -> bool {
        self.replaying
    }

    pub fn has_left_edited_scene(&self) -> bool {
        self.origin.is_some()
    }

    /// Whether stopping now keeps the world as play left it. A level restart
    /// or load, and a game that left the edited scene, put everything back.
    pub(crate) fn keeps_play_results(&self) -> bool {
        !self.replaying && self.origin.is_none()
    }
}

struct Origin {
    scene: SavedScene,
    project: ProjectSaveData,
    undo: UndoStack,
    redo: UndoStack,
    /// Edit-time footstep configuration, dropped by every scene mount.
    footsteps: FootstepEntityConfigs,
}

impl State {
    /// Runs the scripts' level requests once the frame is over.
    pub(crate) fn apply_level_requests(&mut self) {
        let restart = std::mem::take(&mut self.play_scenes.restart_requested);
        if let Some(id) = self.play_scenes.requested.take() {
            self.load_play_scene(id);
        } else if restart {
            self.restart_level();
        }
    }

    /// Runs the level again as it was entered.
    fn restart_level(&mut self) {
        self.replay(|_| {});
        log::info!("[play] nivel reiniciado");
    }

    fn load_play_scene(&mut self, id: u32) {
        let Some(name) = self
            .editor_scenes
            .records
            .get(&id)
            .map(|record| record.name.clone())
        else {
            log::warn!("[script] load_scene: no existe la escena {id}");
            return;
        };
        self.play_scenes.entry = Some((self.script_engine.game_state(), self.player_life));
        self.replay(|state| state.mount_play_scene(id));
        log::info!("[play] escena '{name}' cargada");
    }

    /// Stops play, runs `between` and starts again, keeping the settings the
    /// player chose (language and graphics).
    fn replay(&mut self, between: impl FnOnce(&mut Self)) {
        if !self.preview_playing {
            return;
        }
        let mut graphics = self.graphics_baseline();
        let language = self.i18n.active_language().clone();
        let locale = self.i18n.formatting_locale().clone();
        self.play_scenes.replaying = true;
        self.set_play(false);
        between(self);
        self.set_play(true);
        self.play_scenes.replaying = false;
        // Camera filters are game effects, not settings: the level sets them.
        graphics.camera_filters = self.camera_filters;
        self.restore_play_graphics(graphics);
        self.set_active_language(language);
        self.set_formatting_locale(locale);
    }

    fn set_play(&mut self, playing: bool) {
        self.handle_command(EngineCommand::Common(
            EngineCommandCommon::SetPreviewPlaying { playing },
        ));
    }

    /// Hands variables, inventory and life to the level being started.
    pub(crate) fn apply_entry_state(&mut self) {
        let Some((game, life)) = self.play_scenes.entry.clone() else {
            return;
        };
        self.player_life = life;
        self.sync_player_life_readback();
        let labels = self.script_engine.restore_game_state(game);
        self.script_hud
            .show_inventory(&mut self.player_ui_buttons, &labels);
        self.rebuild_player_ui_overlay();
    }

    /// Replaces the stopped world with another scene, remembering the edited one.
    fn mount_play_scene(&mut self, id: u32) {
        if self.play_scenes.origin.is_none() {
            let Some(origin) = self.capture_origin() else {
                return;
            };
            self.play_scenes.origin = Some(Box::new(origin));
        }
        let Some(origin) = self.play_scenes.origin.as_ref() else {
            return;
        };
        let project = origin.project.clone();
        let footsteps = (origin.scene.id == id).then(|| origin.footsteps.clone());
        let scene = if origin.scene.id == id {
            origin.scene.clone()
        } else if let Some(record) = self.editor_scenes.records.get(&id) {
            record
                .committed
                .as_ref()
                .unwrap_or(&record.baseline)
                .clone()
        } else {
            return;
        };
        self.mount_scene(&project, &scene);
        if let Some(footsteps) = footsteps {
            self.footsteps.configs = footsteps;
        }
    }

    fn capture_origin(&mut self) -> Option<Origin> {
        let mut origin = self.capture_scene_point()?;
        origin.undo = std::mem::take(&mut self.undo_stack);
        origin.redo = std::mem::take(&mut self.redo_stack);
        Some(origin)
    }

    /// The edited scene as it is now, without its undo history.
    fn capture_scene_point(&mut self) -> Option<Origin> {
        let id = self.editor_scenes.active_scene_id;
        let name = self.editor_scenes.records.get(&id)?.name.clone();
        let mut project = self
            .editor_scenes
            .cached_project
            .clone()
            .unwrap_or_else(|| {
                let scenes: Vec<SavedScene> = self
                    .editor_scenes
                    .records
                    .values()
                    .map(|r| r.committed.clone().unwrap_or_else(|| r.baseline.clone()))
                    .collect();
                load_proyect::build_minimal_project_from_store(
                    &self.editor_scenes.game_style,
                    &scenes,
                )
            });
        let snapshot = self.build_save_scene_snapshot();
        // Terrain edits not saved yet must survive the round trip.
        project.worldGen3d = snapshot.world_gen_3d.clone();
        Some(Origin {
            scene: load_proyect::saved_scene_from_snapshot_payload(&snapshot, id, &name),
            project,
            undo: Default::default(),
            redo: Default::default(),
            footsteps: self.footsteps.configs.clone(),
        })
    }

    fn mount_scene(&mut self, project: &ProjectSaveData, scene: &SavedScene) {
        self.script_engine.clear_entity_scripts();
        // Play-time level changes load synchronously.
        self.synchronous_scene_mount = true;
        let applied = load_proyect::apply_editor_scene_switch(self, project, scene);
        self.synchronous_scene_mount = false;
        match applied {
            Ok(_) => {
                self.set_ui_scene(scene.id);
                self.load_play_scene_script(scene.id);
            }
            Err(error) => log::error!("[play] no se pudo cargar la escena: {error}"),
        }
    }

    pub(crate) fn load_play_scene_script(&mut self, id: u32) {
        let source = self.play_scenes.scripts.get(&id).cloned().or_else(|| {
            let project = self.editor_scenes.cached_project.as_ref()?;
            let scene = project.scenes.iter().find(|scene| scene.id == id)?;
            scene.sceneScriptRhai.clone()
        });
        if let Err(error) = self
            .script_engine
            .load_scene_script(id, source.as_deref().unwrap_or_default())
        {
            log::error!("[play] {error}");
        }
    }

    /// Called when play stops: a game that changed scenes goes back to the one
    /// being edited, undo history included.
    pub(crate) fn finish_play_scenes(&mut self) {
        if self.play_scenes.replaying {
            return;
        }
        self.play_scenes.entry = None;
        self.play_scenes.requested = None;
        self.play_scenes.restart_requested = false;
        let Some(origin) = self.play_scenes.origin.take() else {
            self.offer_play_reset();
            return;
        };
        // Everything went back: only an earlier session is left to reset.
        if !self.play_scenes.reset_ready {
            self.play_scenes.reset = None;
        }
        self.mount_scene(&origin.project, &origin.scene);
        self.footsteps.configs = origin.footsteps;
        self.undo_stack = origin.undo;
        self.redo_stack = origin.redo;
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    /// Called before play changes anything. Later sessions keep the first point.
    pub(crate) fn prepare_play_reset(&mut self) {
        if !self.play_scenes.replaying && self.play_scenes.reset.is_none() {
            self.play_scenes.reset = self.capture_scene_point().map(Box::new);
        }
    }

    fn offer_play_reset(&mut self) {
        if self.play_scenes.reset.is_some() && !self.play_scenes.reset_ready {
            self.play_scenes.reset_ready = true;
            send_event(&EngineEvent::PlayResetAvailable { available: true });
        }
    }

    /// The scene on screen is being replaced: there is nothing to go back to.
    pub(crate) fn drop_play_reset(&mut self) {
        self.play_scenes.reset = None;
        if std::mem::take(&mut self.play_scenes.reset_ready) {
            send_event(&EngineEvent::PlayResetAvailable { available: false });
        }
    }

    /// Puts the edited scene back as it was before playing, discarding what was
    /// edited since.
    pub(crate) fn reset_played_scene(&mut self) {
        let active = self.editor_scenes.active_scene_id;
        let point = if self.preview_playing || !self.play_scenes.reset_ready {
            None
        } else {
            self.play_scenes
                .reset
                .take()
                .filter(|point| point.scene.id == active)
        };
        let Some(point) = point else {
            // The editor waits for the reload unless told otherwise.
            send_event(&EngineEvent::Error {
                message: "There is no played scene to reset".to_string(),
            });
            return;
        };
        let Origin {
            scene,
            project,
            footsteps,
            ..
        } = *point;
        self.show_editor_scene_with_world(active, scene, None, Some(&project));
        self.footsteps.configs = footsteps;
        log::info!("[play] escena devuelta a como estaba antes de jugar");
    }
}
