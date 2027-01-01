use super::*;

/// Upper bound for deferring an autosave while the camera is being flown.
const AUTOSAVE_FLY_DEFER_MAX: Duration = Duration::from_millis(750);

impl EditorApplication {
    pub(super) fn request_editor_redraw(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(editor) = self.editor.as_mut() {
            editor.sync_particle_window(event_loop);
            editor.sync_modal_window(event_loop);
            editor.sync_dialog_window(event_loop);
            editor.sync_model_picker_window(event_loop);
            editor.sync_texture_progress_window(event_loop);
            editor.sync_tooltip_window(event_loop);
            editor.sync_terraform_window(event_loop);
            editor.sync_shapes_window(event_loop);
            editor.sync_assistant_window(event_loop);
            editor.sync_element_config_window(event_loop);
            #[cfg(feature = "profiling")]
            editor.sync_profiler_window(event_loop);
            if editor.can_present() {
                editor.window.request_redraw();
            }
            #[cfg(feature = "profiling")]
            let has_aux = editor.modal_window.is_some()
                || editor.dialog_window.is_some()
                || editor.model_picker_window.is_some()
                || editor.texture_progress_window.is_some()
                || editor.tooltip_window.is_some()
                || editor.terraform_window.is_some()
                || editor.shapes_window.is_some()
                || editor.assistant_window.is_some()
                || editor.element_config_window.is_some()
                || editor.profiler_window.is_some();
            #[cfg(not(feature = "profiling"))]
            let has_aux = editor.modal_window.is_some()
                || editor.dialog_window.is_some()
                || editor.model_picker_window.is_some()
                || editor.texture_progress_window.is_some()
                || editor.tooltip_window.is_some()
                || editor.terraform_window.is_some()
                || editor.shapes_window.is_some()
                || editor.assistant_window.is_some()
                || editor.element_config_window.is_some();
            if has_aux {
                let now = Instant::now();
                if now >= self.next_aux_frame_at {
                    self.next_aux_frame_at =
                        now + Duration::from_nanos(1_000_000_000 / AUX_WINDOW_FPS);
                    if let Some(modal) = editor.modal_window.as_ref() {
                        modal.request_redraw();
                    }
                    if let Some(dialog) = editor.dialog_window.as_ref() {
                        dialog.request_redraw();
                    }
                    if let Some(picker) = editor.model_picker_window.as_ref() {
                        picker.request_redraw();
                    }
                    if let Some(progress) = editor.texture_progress_window.as_ref() {
                        progress.request_redraw();
                    }
                    if let Some(tooltip) = editor.tooltip_window.as_ref() {
                        tooltip.request_redraw();
                    }
                    if let Some(terraform) = editor.terraform_window.as_ref() {
                        terraform.request_redraw();
                    }
                    if let Some(shapes) = editor.shapes_window.as_ref() {
                        shapes.request_redraw();
                    }
                    if let Some(assistant) = editor.assistant_window.as_ref() {
                        assistant.request_redraw();
                    }
                    if let Some(config) = editor.element_config_window.as_ref() {
                        config.request_redraw();
                    }
                    #[cfg(feature = "profiling")]
                    if let Some(profiler) = editor.profiler_window.as_ref() {
                        profiler.request_redraw();
                    }
                }
            }
        }
    }

    pub(super) fn send_engine(&mut self, command: Value) {
        // Motor in-process: si ya está cargado se despacha ya; si no, se encola para
        // el primer frame tras `attach_engine`.
        if let Some(editor) = self.editor.as_mut() {
            if editor.engine.is_some() {
                editor.handle_engine_command(&command);
            } else {
                editor.app.send_engine(command);
            }
        }
    }

    /// The user asked to close the application.
    pub(super) fn close_application(&mut self) {
        let confirm = self.cli.confirm_exit;
        let Some(editor) = self.editor.as_mut() else {
            exit_editor_now(self.cli.temp_extract_dir.as_deref());
        };
        // Unsaved script text is asked about first.
        if !editor.app.saving && crate::editor::script_editors::ask_before_exit(&mut editor.app) {
            editor.window.request_redraw();
            return;
        }
        let snapshot = if confirm && editor.app.fast_exit_eligible() {
            editor
                .engine
                .as_ref()
                .and_then(InProcessEngine::save_snapshot_value)
        } else {
            None
        };
        if editor
            .app
            .request_close_with_snapshot(confirm, snapshot.as_ref())
        {
            exit_editor_now(self.cli.temp_extract_dir.as_deref());
        }
        self.exit_request_pending = true;
        // La modal nativa se dibuja en el propio editor: no lo pausamos
        // (pausado no se producen frames y no se podría interactuar).
        if let Some(engine) = editor.engine.as_mut() {
            engine.release_cursor();
        }
        editor.window.request_redraw();
    }

    /// Aplica la acción de salida de la modal nativa o del puente de mensajes.
    /// Devuelve `true` si el host debe terminar el proceso ahora.
    pub(super) fn apply_exit_action(&mut self, action: ExitAction) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        // The file dialog must not end up under the always-on-top confirmation.
        let picks_path = action == ExitAction::Save && editor.app.project_dir.is_none();
        if picks_path && let Some(modal) = editor.modal_window.as_ref() {
            modal.set_on_top(false);
        }
        let exit = editor.app.choose_exit(action);
        if picks_path && let Some(modal) = editor.modal_window.as_ref() {
            modal.set_on_top(true);
        }
        if !exit {
            editor.paused = false;
            editor.window.request_redraw();
        }
        self.exit_request_pending = editor.app.exit_confirm_open;
        exit
    }

    pub(super) fn handle_message(&mut self, message: Value) -> bool {
        let kind = message.get("type").and_then(Value::as_str).unwrap_or("");

        match kind {
            "engine_command" => {
                if let Some(command) = message.get("command") {
                    if command.get("cmd").and_then(Value::as_str) == Some("set_autosave") {
                        let enabled = command
                            .get("enabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        if let Some(editor) = self.editor.as_mut() {
                            // El autosave lo ejecuta el editor Rust al recibir `autosave_tick`.
                            editor.app.auto_save_enabled = enabled && editor.app.has_saved_once;
                        }
                    }
                    if let Some(editor) = self.editor.as_mut() {
                        editor.app.apply_engine_command(command);
                    }
                    self.send_engine(command.clone());
                }
            }
            "viewport_bounds" => {
                // La geometría del motor la manda el editor.
            }
            "editor_state" => {
                if let Some(editor) = self.editor.as_mut() {
                    if let Some(enabled) = message.get("auto_save_enabled").and_then(Value::as_bool)
                    {
                        editor.app.auto_save_enabled = enabled;
                    }
                    if let Some(saved) = message.get("has_saved_once").and_then(Value::as_bool) {
                        editor.app.has_saved_once = saved;
                    }
                    if let Some(saving) = message.get("saving").and_then(Value::as_bool) {
                        editor.app.saving = saving;
                    }
                }
            }
            "save_request" => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.begin_save(false);
                }
            }
            "exit_cancelled" => {
                self.apply_exit_action(ExitAction::Cancel);
            }
            "exit_after_save" => return self.apply_exit_action(ExitAction::Save),
            "exit" => return self.apply_exit_action(ExitAction::Discard),
            _ => {}
        }

        false
    }

    /// Processes engine events that affect saving and world settings.
    pub(super) fn handle_engine_save_event(&mut self, value: &Value) {
        match value.get("event").and_then(Value::as_str).unwrap_or("") {
            "autosave_tick" => {
                if self.camera_flying() {
                    // Do not start an autosave in the middle of a camera fly;
                    // poll_deferred_autosave runs it briefly after the flight.
                    self.deferred_autosave_deadline
                        .get_or_insert_with(|| Instant::now() + AUTOSAVE_FLY_DEFER_MAX);
                } else {
                    self.start_autosave();
                }
            }
            "ready" => self.schedule_world_sync(),
            "editor_scene_switched" | "project_loaded_2d" | "project_loaded_3d" => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.request_world_sync();
                    editor.app.request_asset_sync();
                }
            }
            "editor_scenes_updated" => {
                let reason = value
                    .get("update_reason")
                    .and_then(Value::as_str)
                    .unwrap_or("sync");
                if matches!(reason, "boot" | "project_loaded" | "scene_deleted")
                    && let Some(editor) = self.editor.as_mut()
                {
                    editor.app.request_world_sync();
                }
            }
            _ => {}
        }
    }

    /// Applies a save snapshot and, if a save is pending, starts its writer.
    pub(super) fn handle_save_snapshot(
        &mut self,
        scene: Value,
        mirror: crate::editor::app::SaveSnapshotMirror,
    ) {
        let _save_apply =
            super::frame_timing::gap_detail_span(super::frame_timing::GapDetail::SaveApply);
        // Keep the MCP event stream informed without cloning the whole scene.
        crate::editor::mcp::record_editor_event(json!({ "event": "save_snapshot_ready" }));
        let saving = self.editor.as_ref().is_some_and(|editor| {
            editor
                .app
                .pending_save
                .as_ref()
                .is_some_and(|pending| pending.state.is_some())
        });
        if let Some(editor) = self.editor.as_mut() {
            editor
                .app
                .apply_world_snapshot_event(&scene, mirror, saving);
        }
        self.start_save_write(scene);
    }

    fn camera_flying(&self) -> bool {
        self.editor.as_ref().is_some_and(|editor| {
            editor
                .engine
                .as_ref()
                .is_some_and(InProcessEngine::is_editor_camera_flying)
        })
    }

    fn start_autosave(&mut self) {
        if let Some(editor) = self.editor.as_mut() {
            editor.app.on_autosave_tick();
        }
    }

    /// Runs an autosave deferred during camera flight once the camera stops or
    /// the bounded deferral ends.
    pub(super) fn poll_deferred_autosave(&mut self) {
        let Some(deadline) = self.deferred_autosave_deadline else {
            return;
        };
        let now = Instant::now();
        if autosave_still_deferred(self.camera_flying(), deadline, now) {
            return;
        }
        self.deferred_autosave_deadline = None;
        self.start_autosave();
    }

    /// Pide un snapshot de mundo tras `ready` (deja aplicar la escena de arranque).
    pub(super) fn schedule_world_sync(&self) {
        let proxy = self.proxy.clone();
        std::thread::Builder::new()
            .name("world-sync".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1200));
                let _ = proxy.send_event(UserEvent::WorldSync);
            })
            .ok();
    }

    /// Ensambla y escribe el proyecto en un hilo aparte.
    pub(super) fn start_save_write(&mut self, engine_scene: Value) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some((project_dir, state, build_target)) = editor.app.take_pending_save() else {
            editor.app.flush_deferred_world_mirror();
            return;
        };
        if !build_target {
            editor.app.mark_save_writing();
        }
        let overlay: crate::editor::app::EditorSaveOverlay = editor.app.capture_save_overlay();

        let project_type = editor.app.project_type_string(&state);
        let game_style = editor.app.game_style_string(&state);
        let extract_dir = editor.app.extract_dir.clone();
        editor.app.push_log_line(
            "[Guardar] escribiendo el proyecto…",
            log::Level::Debug,
            rai_engine_core::logging::LogLayer::Editor,
        );
        let proxy = self.proxy.clone();

        let spawned = std::thread::Builder::new()
            .name("save-writer".into())
            .spawn(move || {
                // A panic must still finish the save, or the editor could never close.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    // Detach the shared snapshot on this worker, never on the UI thread.
                    let mut state = match Arc::try_unwrap(state) {
                        Ok(state) => state,
                        Err(state) => (*state).clone(),
                    };
                    crate::editor::app::apply_save_overlay(&mut state, overlay);
                    let target = if build_target {
                        crate::editor::save::SaveTarget::BuildPayload(&project_dir)
                    } else {
                        crate::editor::save::SaveTarget::Project(&project_dir)
                    };
                    crate::editor::save::write_save(
                        &engine_scene,
                        &state,
                        &project_type,
                        &game_style,
                        target,
                        extract_dir.as_deref(),
                    )
                }))
                .unwrap_or_else(|_| Err("el hilo de guardado fallo".to_string()));
                let _ = proxy.send_event(UserEvent::SaveFinished(result));
            });

        if let Err(error) = spawned {
            // The closure (and its state handle) was dropped; the mirror can
            // apply now without detaching the editor state.
            editor.app.flush_deferred_world_mirror();
            editor.app.complete_save(Err(format!(
                "no se pudo crear el hilo de guardado: {error}"
            )));
        }
    }
}

/// Whether the deferred autosave must keep waiting for the camera flight.
pub(super) fn autosave_still_deferred(flying: bool, deadline: Instant, now: Instant) -> bool {
    flying && now < deadline
}
