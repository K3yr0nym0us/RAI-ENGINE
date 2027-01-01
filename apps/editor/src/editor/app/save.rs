use super::project_name::{FolderState, folder_state};
use super::*;

use std::sync::Arc;

use rai_engine_core::logging::{LogLayer, short_value};

const MAX_LOG_ERROR_CHARS: usize = 200;

/// Guardado en curso: esperando el estado de la UI y/o el snapshot del motor.
pub struct PendingSave {
    pub id: u64,
    pub project_dir: PathBuf,
    /// Copy-on-write snapshot of the editor state taken when the save begins.
    pub state: Option<Arc<ProjectState>>,
    pub silent: bool,
    /// El hilo de escritura ya arrancó (el timeout deja de aplicar).
    pub writing: bool,
    /// Guardado intermedio para un build de juego: no se adopta como
    /// `project_dir` del proyecto ni se notifica al motor al terminar.
    pub build_target: bool,
}

/// Why a save cannot start.
pub const BUSY: &str = "project cannot be saved now (engine not ready, play mode running or a save already in progress)";

/// Result of an MCP `save_project` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveStart {
    Started(u64),
    Queued,
}

impl EditorApp {
    pub fn can_save(&self) -> bool {
        // During play the engine holds the running game, not the level.
        self.status == EditorStatus::Ready && !self.saving && !self.preview_playing
    }

    /// Guarda en la carpeta del proyecto. Sin carpeta todavía, pide el nombre
    /// (salvo en autosave) y no devuelve id: el guardado empieza al confirmarlo.
    pub fn begin_save(&mut self, silent: bool) -> Option<u64> {
        if !self.can_save() {
            return None;
        }
        match self.project_dir.clone() {
            Some(dir) => self.begin_save_inner(dir, silent, false),
            None => {
                if !silent && self.project_name.is_none() {
                    self.project_name = Some(Default::default());
                }
                None
            }
        }
    }

    /// Saves now, or queues one save for when play mode or the running save ends.
    pub fn request_agent_save(&mut self, dir: Option<PathBuf>) -> Result<SaveStart, String> {
        if let Some(dir) = &dir {
            self.validate_save_folder(dir)?;
        }
        if self.agent_save_queued {
            if dir.is_some() {
                self.agent_save_dir = dir;
            }
            return Ok(SaveStart::Queued);
        }
        if dir.is_none() && self.project_dir.is_none() {
            return Err("path is required for the first save".into());
        }
        if self.status != EditorStatus::Ready {
            return Err(BUSY.to_string());
        }
        if self.saving || self.preview_playing {
            self.agent_save_queued = true;
            self.agent_save_dir = dir;
            return Ok(SaveStart::Queued);
        }
        match self.start_agent_save(dir) {
            Some(id) => Ok(SaveStart::Started(id)),
            None => Err(BUSY.to_string()),
        }
    }

    fn start_agent_save(&mut self, dir: Option<PathBuf>) -> Option<u64> {
        let dir = dir.or_else(|| self.project_dir.clone())?;
        self.begin_save_inner(dir, false, false)
    }

    /// Starts the queued MCP save once the editor is out of play and idle.
    pub(crate) fn run_queued_agent_save(&mut self) -> bool {
        if !self.agent_save_queued
            || self.status != EditorStatus::Ready
            || self.saving
            || self.preview_playing
        {
            return false;
        }
        let dir = self.agent_save_dir.take();
        self.agent_save_queued = false;
        match self.start_agent_save(dir.clone()) {
            Some(_) => true,
            None => {
                self.agent_save_queued = true;
                self.agent_save_dir = dir;
                false
            }
        }
    }

    fn validate_save_folder(&self, dir: &Path) -> Result<(), String> {
        if !dir.is_absolute() {
            return Err("path must be an absolute project folder".into());
        }
        if self.project_dir.as_deref() != Some(dir) && folder_state(dir) != FolderState::Free {
            return Err(format!(
                "{} already exists; choose a new or empty folder",
                dir.display()
            ));
        }
        Ok(())
    }

    /// Saves now, or as soon as the running save ends.
    pub(crate) fn request_save(&mut self) {
        if self.saving {
            self.save_queued = true;
        } else {
            self.begin_save(true);
        }
    }

    /// Removes a session folder, waiting for a running save that may read it.
    pub(crate) fn discard_session_folder(&mut self, folder: PathBuf) {
        if self.saving {
            self.pending_discards.push(folder);
        } else {
            crate::editor::user_textures::discard_folder(&folder);
        }
    }

    /// What waited for the save that just ended.
    /// Starts the queued MCP save as soon as the running save ends.
    fn finish_deferred(&mut self) {
        for folder in std::mem::take(&mut self.pending_discards) {
            crate::editor::user_textures::discard_folder(&folder);
        }
        if self.agent_save_queued {
            if self.run_queued_agent_save() {
                self.save_queued = false;
            }
        } else if self.save_queued {
            self.begin_save(true);
        }
    }

    /// Primer guardado, ya con la carpeta elegida.
    pub(crate) fn begin_save_to_folder(&mut self, dir: PathBuf) -> Option<u64> {
        if !self.can_save() {
            return None;
        }
        self.begin_save_inner(dir, false, false)
    }

    /// Escribe el payload de un build en un directorio temporal.
    pub fn begin_build_payload(&mut self, dir: PathBuf) -> Option<u64> {
        if !self.can_save() {
            return None;
        }
        self.begin_save_inner(dir, true, true)
    }
    fn begin_save_inner(
        &mut self,
        project_dir: PathBuf,
        silent: bool,
        build_target: bool,
    ) -> Option<u64> {
        let _prep = crate::editor::host::frame_timing::span(
            crate::editor::host::frame_timing::Stage::UiSavePrep,
        );
        self.request_seq = self.request_seq.wrapping_add(1);
        let id = self.request_seq;
        self.saving = true;
        self.save_error = None;
        if !build_target {
            self.background_tasks
                .save_started(std::time::Instant::now());
            // A new normal save invalidates the previous successful one until
            // it finishes; a failed or in-progress save must never count.
            self.recent_save = None;
            // This save already carries what a queued one would.
            self.save_queued = false;
            self.agent_save_queued = false;
            self.agent_save_dir = None;
            self.push_log_line(
                if silent {
                    "[Autoguardado] guardando…".to_string()
                } else {
                    format!(
                        "[Guardar] guardando en {}",
                        short_value(&project_dir.to_string_lossy(), MAX_LOG_ERROR_CHARS)
                    )
                },
                log::Level::Debug,
                LogLayer::Editor,
            );
        }
        // El editor posee el estado del proyecto (cargado del manifest o
        // actualizado por sus propias ventanas). The effective overrides are
        // applied in place once; the pending save shares the state copy-on-write.
        apply_worldgen_overrides(&mut self.project_state, &self.worldgen);
        let state = self.project_state.share_arc();
        self.pending_save = Some(PendingSave {
            id,
            project_dir,
            state: Some(state),
            silent,
            writing: false,
            build_target,
        });
        self.send_engine(json!({ "cmd": "export_save_snapshot" }));
        self.spawn_save_timeout(id);
        Some(id)
    }

    /// Project state with the worldgen panel overrides the save would persist.
    fn effective_save_state(&self) -> ProjectState {
        let mut state = self.project_state.clone_state();
        apply_worldgen_overrides(&mut state, &self.worldgen);
        state
    }

    /// Effective state with the native editor fields the save writer adds.
    pub(crate) fn current_save_state(&self) -> ProjectState {
        let mut state = self.effective_save_state();
        self.collect_editor_state(&mut state);
        state
    }

    /// Captures the native editor data the save writer merges into the project
    /// state. Small values only: the large project state is shared as an `Arc`
    /// and any JSON conversion happens on the writer thread.
    pub(crate) fn capture_save_overlay(&self) -> EditorSaveOverlay {
        EditorSaveOverlay {
            ui_screens: self.ui_screens.clone(),
            scene_scripts: self.scene_scripts.clone(),
            footsteps: self.footstep_settings.clone(),
        }
    }

    /// Extrae el estado pendiente cuando llega el snapshot del motor.
    /// Copies into `state` what the native editor owns and the engine snapshot
    /// does not carry.
    pub fn collect_editor_state(&self, state: &mut ProjectState) {
        apply_save_overlay(state, self.capture_save_overlay());
    }

    pub fn take_pending_save(&mut self) -> Option<(PathBuf, Arc<ProjectState>, bool)> {
        let pending = self.pending_save.as_mut()?;
        let state = pending.state.take()?;
        pending.writing = true;
        let project_dir = pending.project_dir.clone();
        Some((project_dir, state, pending.build_target))
    }

    /// The engine snapshot arrived: the save task moves to its writing step.
    pub(crate) fn mark_save_writing(&mut self) {
        if self
            .pending_save
            .as_ref()
            .is_some_and(|pending| pending.build_target)
        {
            return;
        }
        self.background_tasks
            .save_writing(std::time::Instant::now());
    }

    /// Finaliza el guardado en curso con el resultado del hilo de escritura.
    pub fn complete_save(&mut self, result: Result<SaveSuccess, String>) {
        let Some(pending) = self.pending_save.take() else {
            return;
        };
        self.saving = false;

        match result {
            Ok(success) if pending.build_target => {
                // Empaquetado intermedio del build: no se adopta como ruta
                // del proyecto; el job de cook toma el temporal desde aquí.
                self.push_log(
                    format!("[Build] proyecto empaquetado: {}", success.summary()),
                    false,
                );
                if let Some(build) = self.pending_build.take() {
                    self.start_build_job(success.project_dir.clone(), build);
                }
            }
            Ok(success) => {
                self.project_dir = Some(success.project_dir.clone());
                self.has_saved_once = true;
                self.save_error = None;
                self.recent_save = Some(RecentSave {
                    completed_at: std::time::Instant::now(),
                    fingerprint: success.fingerprint,
                });
                let prefix = if pending.silent {
                    "[Autoguardado]"
                } else {
                    "[Guardar]"
                };
                self.push_log(
                    format!("{prefix} {}: {}", success.name(), success.summary()),
                    false,
                );
                self.background_tasks.save_done(std::time::Instant::now());
                self.notify_engine_project_saved();
            }
            Err(message) => {
                if pending.build_target {
                    self.pending_build = None;
                    self.push_log(
                        format!(
                            "[Build] error al empaquetar: {}",
                            short_value(&message, MAX_LOG_ERROR_CHARS)
                        ),
                        true,
                    );
                } else {
                    self.recent_save = None;
                    self.save_error = Some(message.clone());
                    self.background_tasks
                        .save_failed(message.clone(), std::time::Instant::now());
                    self.push_log(
                        format!(
                            "[Guardar] error: {}",
                            short_value(&message, MAX_LOG_ERROR_CHARS)
                        ),
                        true,
                    );
                }
            }
        }
        self.finish_deferred();
    }

    /// Falla un guardado que excedió el tiempo de espera.
    pub fn timeout_save(&mut self, id: u64) {
        let Some(pending) = self.pending_save.as_ref() else {
            return;
        };
        if pending.id != id {
            return;
        }
        if pending.writing {
            return;
        }
        // The engine holds the snapshot until every entity of the scene exists.
        if self.scene_stream.is_some() {
            self.spawn_save_timeout(id);
            return;
        }
        let was_build = pending.build_target;
        self.pending_save = None;
        if was_build {
            self.pending_build = None;
        } else {
            self.recent_save = None;
        }
        self.saving = false;
        let message = self.text().save_timeout.to_string();
        self.save_error = Some(message.clone());
        if !was_build {
            self.background_tasks
                .save_failed(message.clone(), std::time::Instant::now());
        }
        self.push_log(message.clone(), true);
        self.finish_deferred();
    }

    /// Lanza un hilo que dispara el timeout si el guardado no arranca.
    fn spawn_save_timeout(&self, id: u64) {
        let Some(proxy) = self.proxy.clone() else {
            return;
        };
        std::thread::Builder::new()
            .name("save-timeout".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                let _ = proxy.send_event(UserEvent::SaveTimeout(id));
            })
            .ok();
    }

    /// Autosave disparado por el motor (`autosave_tick`).
    pub fn on_autosave_tick(&mut self) -> Option<u64> {
        if !self.auto_save_enabled || !self.has_saved_once || self.saving {
            return None;
        }
        self.begin_save(true)
    }

    pub fn toggle_auto_save(&mut self) {
        if !self.has_saved_once {
            return;
        }
        self.auto_save_enabled = !self.auto_save_enabled;
        self.send_engine(serde_json::json!({
            "cmd": "set_autosave",
            "enabled": self.auto_save_enabled
        }));
    }

    pub fn project_type_string(&self, state: &ProjectState) -> String {
        state
            .project_type
            .clone()
            .unwrap_or_else(|| self.cli.context.project_type.as_str().to_string())
    }

    pub fn game_style_string(&self, state: &ProjectState) -> String {
        state
            .game_style
            .clone()
            .unwrap_or_else(|| self.cli.context.game_style.as_str().to_string())
    }

    fn notify_engine_project_saved(&self) {
        let Some(extract_dir) = self.extract_dir.as_ref() else {
            return;
        };
        // Solo si el motor ya está montando un proyecto extraído con manifiesto.
        if !extract_dir.join("manifest.json").is_file() {
            return;
        }
        self.send_engine(serde_json::json!({
            "cmd": "notify_project_saved",
            "extract_dir": extract_dir.to_string_lossy(),
        }));
    }
}

/// Native editor data merged into the project state on the writer thread.
pub(crate) struct EditorSaveOverlay {
    ui_screens: UiScreenLists,
    scene_scripts: std::collections::BTreeMap<u64, String>,
    footsteps: rai_engine_core::footsteps::FootstepSettings,
}

/// Applies the worldgen panel overrides the save persists.
fn apply_worldgen_overrides(
    state: &mut ProjectState,
    worldgen: &crate::editor::worldgen::WorldGenState,
) {
    if !worldgen.biome_textures_synced {
        return;
    }
    state.worldgen_biome_textures = worldgen.panel.biome_texture_overrides.clone();
    state.worldgen_biome_footsteps = Some(worldgen.panel.biome_footstep_sounds.clone());
    state.worldgen_mud_texture = worldgen
        .panel
        .mud_texture_override
        .clone()
        .filter(|path| !path.is_empty());
    state.worldgen_mud_footstep = Some(worldgen.panel.mud_footstep_sound.clone());
    state.worldgen_biome_scatter = Some(
        worldgen
            .panel
            .biome_scatter_entries
            .iter()
            .map(|entries| {
                entries
                    .iter()
                    .map(
                        |entry| crate::editor::project_state::WorldgenScatterEntryConfig {
                            model_id: entry.model_id.clone(),
                            customized: entry.customized,
                            max_instances: entry.rules.max_instances,
                            density: entry.rules.density,
                            min_distance: entry.rules.min_distance,
                            altitude_min: entry.rules.altitude_min,
                            altitude_max: entry.rules.altitude_max,
                            max_slope_deg: entry.rules.max_slope_deg,
                            scale_min: entry.rules.scale_min,
                            scale_max: entry.rules.scale_max,
                            random_rotation: entry.rules.random_rotation,
                            cluster_enabled: entry.rules.cluster_enabled,
                            cluster_size: entry.rules.cluster_size,
                            blend_ground: entry.rules.blend_ground,
                            blend_height: entry.rules.blend_height,
                            collision: entry.rules.collision,
                        },
                    )
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_else(|_| std::array::from_fn(|_| Vec::new())),
    );
}

/// Merges the editor overlay into `state`; runs on the writer thread.
pub(crate) fn apply_save_overlay(state: &mut ProjectState, overlay: EditorSaveOverlay) {
    let screens = |list: &[UiScreenEntry]| {
        crate::editor::ui_scope::infos(list)
            .iter()
            .map(|screen| json!(screen))
            .collect()
    };
    state.player_ui_screens = screens(&overlay.ui_screens.player);
    state.menu_ui_screens = screens(&overlay.ui_screens.menu);
    state.belt_ui_screens = screens(&overlay.ui_screens.belt);
    state.life_ui_screens = screens(&overlay.ui_screens.life);
    state.ui_selections = overlay
        .ui_screens
        .selections
        .iter()
        .map(|selection| json!(selection))
        .collect();
    for scene in state.scenes.iter_mut() {
        if let Some(id) = scene.get("id").and_then(Value::as_u64)
            && let Some(script) = overlay.scene_scripts.get(&id)
        {
            scene["sceneScriptRhai"] = json!(script);
        }
    }
    state.footsteps = overlay.footsteps;
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod tests;
