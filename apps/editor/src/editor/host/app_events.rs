use super::*;

impl ApplicationHandler<UserEvent> for EditorApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.editor.is_some() {
            return;
        }
        crate::editor::plugin_runtime::activate_project(
            self.cli.project_dir.as_deref().map(std::path::Path::new),
        );

        let attributes = Window::default_attributes()
            .with_title(main_window_title(
                self.cli.context.is_3d(),
                self.cli.project_dir.as_deref().map(std::path::Path::new),
            ))
            .with_maximized(true)
            .with_window_icon(app_window_icon())
            .with_inner_size(initial_window_size(event_loop))
            .with_min_inner_size(LogicalSize::new(
                crate::editor::theme::MIN_WINDOW_WIDTH,
                crate::editor::theme::MIN_WINDOW_HEIGHT,
            ));

        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .expect("No se pudo crear la ventana del editor"),
        );

        match EditorWindow::new(Arc::clone(&window), self.cli.clone()) {
            Ok(editor) => {
                log::info!(
                    "[editor] ventana lista (proyecto={}, estilo={}, locale={})",
                    self.cli.context.project_type.as_str(),
                    self.cli.context.game_style.as_str(),
                    self.cli.locale.as_str()
                );
                self.editor = Some(editor);
                window.focus_window();

                // Las líneas de arranque llegaron antes de crear la ventana.
                let pending = std::mem::take(&mut self.pending_logs);
                if let Some(editor) = self.editor.as_mut() {
                    for entry in pending {
                        editor
                            .app
                            .push_log_line(entry.text, entry.level, entry.layer);
                    }
                }

                // La UI se pinta ya; inicia el MCP local y luego carga el motor.
                if let Some(editor) = self.editor.as_mut() {
                    let project = editor.app.cli.project_dir.as_ref().cloned();
                    if let Err(message) = crate::editor::mcp::start(self.proxy.clone(), project) {
                        log::warn!("[editor] MCP server not started: {message}");
                    }
                    editor.app.proxy = Some(self.proxy.clone());
                    editor.app.engine_loading = true;
                    editor.app.engine_error = None;
                    let engine_label = if self.cli.context.is_3d() { "3D" } else { "2D" };
                    editor
                        .app
                        .push_log(format!("[Editor] Cargando motor {engine_label}…"), false);
                    if let Err(message) = editor.spawn_engine_loader(self.proxy.clone()) {
                        editor.fail_engine(message);
                    }
                }

                window.request_redraw();
            }
            Err(message) => {
                log::error!("[editor] {message}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        super::frame_timing::note_loop_activity();
        let class = match &event {
            UserEvent::Mcp(_) => super::frame_timing::EventClass::Mcp,
            UserEvent::EngineEvent(_) | UserEvent::SaveSnapshot { .. } => {
                super::frame_timing::EventClass::Engine
            }
            _ => super::frame_timing::EventClass::OtherUser,
        };
        let _event = super::frame_timing::event_span(class);
        match event {
            UserEvent::Mcp(call) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.handle_mcp_call(call);
                } else {
                    let _ = call.reply.send(Err("editor window is not ready".into()));
                }
            }
            UserEvent::SaveSnapshot { scene, mirror } => {
                self.handle_save_snapshot(*scene, *mirror);
            }
            UserEvent::EngineEvent(mut value) => {
                // Legacy JSON save snapshot: take the scene by ownership so the
                // huge payload is never cloned, logged or stored in the MCP log.
                if value.get("event").and_then(Value::as_str) == Some("save_snapshot_ready") {
                    let scene = value
                        .get_mut("scene")
                        .map(Value::take)
                        .unwrap_or(Value::Null);
                    let mirror = crate::editor::app::SaveSnapshotMirror::from_scene(&scene);
                    self.handle_save_snapshot(scene, mirror);
                    return;
                }
                if let Some(name) = value.get("event").and_then(Value::as_str) {
                    if name == "entity_hovered" {
                        let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
                        crate::editor::diagnostics::breadcrumb("hover", format!("entity {id}"));
                    } else if name == "entity_unhovered" {
                        crate::editor::diagnostics::breadcrumb("hover", "none");
                    }
                }
                if value.get("event").and_then(Value::as_str) == Some("entity_list")
                    && let Some(editor) = self.editor.as_mut()
                {
                    let scene_id = editor.app.active_scene_id();
                    editor
                        .app
                        .coordination
                        .decorate_entity_list(&mut value, scene_id);
                }
                crate::editor::mcp::record_engine_event(&value);
                // Las miniaturas llevan píxeles RGBA: se enrutan al backend de
                // previews y no pasan por el log ni por el handler general.
                if value.get("event").and_then(Value::as_str) == Some("model_thumbnail") {
                    if let Some(editor) = self.editor.as_mut() {
                        editor.app.model_thumbnails.handle_engine_event(&value);
                    }
                    return;
                }
                self.handle_engine_save_event(&value);
                if let Some(editor) = self.editor.as_mut() {
                    // Espejo del menú UI del juego (informativo: el gate de ESC
                    // en forward_input ahora depende de la edición HUD, no de esto).
                    match value.get("event").and_then(Value::as_str) {
                        Some("ui_menu_changed") => {
                            editor.play_ui_menu_open =
                                value.get("open").and_then(Value::as_bool).unwrap_or(false);
                        }
                        Some("preview_playing_changed")
                            if value.get("playing").and_then(Value::as_bool) == Some(false) =>
                        {
                            editor.play_ui_menu_open = false;
                        }
                        Some("preview_playing_changed")
                            if value.get("playing").and_then(Value::as_bool) == Some(true) =>
                        {
                            // Al entrar en play el foco de egui queda limpio:
                            // ningún botón del sidebar retiene el teclado
                            // (flechas/Enter/Espacio) frente al motor.
                            editor.clear_editor_keyboard_focus();
                        }
                        _ => {}
                    }
                    editor.app.log_engine_event(&value);
                    editor.app.handle_engine_event(&value);
                }
            }
            UserEvent::StdinMessage(value) => {
                let should_exit = self.handle_message(value);
                if should_exit {
                    exit_editor_now(self.cli.temp_extract_dir.as_deref());
                }
            }
            UserEvent::SaveFinished(result) => {
                let ok = result.is_ok();
                let error = result.as_ref().err().cloned();
                let path = result
                    .as_ref()
                    .ok()
                    .map(|s| s.project_dir.to_string_lossy().into_owned());
                crate::editor::mcp::record_editor_event(serde_json::json!({
                    "event": "editor_save_finished",
                    "ok": ok,
                    "error": error,
                    "path": path,
                }));
                let mut exit = false;
                if let Some(editor) = self.editor.as_mut() {
                    // The writer dropped the shared state before reporting.
                    editor.app.flush_deferred_world_mirror();
                    let previous_path = editor.app.project_dir.clone();
                    editor.app.complete_save(result);
                    if editor.app.project_dir != previous_path {
                        editor.window.set_title(&main_window_title(
                            editor.app.cli.context.is_3d(),
                            editor.app.project_dir.as_deref(),
                        ));
                    }
                    exit = editor.app.finish_exit_save(error);
                }
                if exit {
                    exit_editor_now(self.cli.temp_extract_dir.as_deref());
                }
            }
            UserEvent::SaveTimeout(id) => {
                if let Some(editor) = self.editor.as_mut() {
                    let was_saving = editor.app.saving;
                    editor.app.timeout_save(id);
                    // A timeout that arrives after the write started changes nothing.
                    if was_saving && !editor.app.saving {
                        let error = editor.app.text().save_timeout.to_string();
                        editor.app.finish_exit_save(Some(error));
                    }
                }
            }
            UserEvent::WorldSync => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.request_world_sync();
                    editor.app.request_asset_sync();
                }
            }
            UserEvent::EngineReady(state) => {
                crate::editor::mcp::record_editor_event(serde_json::json!({
                    "event": "editor_engine_ready",
                    "projectType": "3d",
                }));
                if let Some(editor) = self.editor.as_mut() {
                    editor.attach_engine(*state);
                    editor
                        .app
                        .send_engine(crate::editor::ui::sidebar_left::sync_command(&editor.app));
                }
            }
            UserEvent::Engine2dReady(state) => {
                crate::editor::mcp::record_editor_event(serde_json::json!({
                    "event": "editor_engine_ready",
                    "projectType": "2d",
                }));
                if let Some(editor) = self.editor.as_mut() {
                    editor.attach_engine2d(*state);
                }
            }
            UserEvent::EngineFailed(message) => {
                crate::editor::mcp::record_editor_event(serde_json::json!({
                    "event": "editor_engine_failed",
                    "message": message,
                }));
                if let Some(editor) = self.editor.as_mut() {
                    editor.fail_engine(message);
                }
            }
            UserEvent::PluginProgress(payload) => {
                if let Some(editor) = self.editor.as_mut() {
                    crate::editor::plugin_runtime::apply_progress(&mut editor.app, &payload);
                }
            }
            UserEvent::PluginFinished(payload) => {
                if let Some(editor) = self.editor.as_mut() {
                    crate::editor::plugin_runtime::apply_finished(&mut editor.app, &payload);
                }
            }
            UserEvent::Log(entry) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor
                        .app
                        .push_log_line(entry.text, entry.level, entry.layer);
                } else {
                    self.pending_logs.push(entry);
                }
            }
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        super::frame_timing::note_loop_activity();
        let _event = super::frame_timing::event_span(super::frame_timing::EventClass::Device);
        if let winit::event::DeviceEvent::MouseMotion { delta } = event
            && let Some(editor) = self.editor.as_mut()
        {
            editor.device_motion(delta.0, delta.1);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        super::frame_timing::note_loop_activity();
        let mut event_span = Some(super::frame_timing::event_span(
            super::frame_timing::EventClass::Window,
        ));
        if self.block_for_confirmation(window_id, &event) {
            return;
        }
        if self
            .editor
            .as_ref()
            .and_then(|editor| editor.dialog_window.as_ref())
            .is_some_and(|window| window.window_id() == window_id)
        {
            self.handle_dialog_window_event(event);
            return;
        }
        let is_model_picker = self.editor.as_ref().is_some_and(|editor| {
            editor
                .model_picker_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_model_picker {
            self.handle_model_picker_window_event(event);
            return;
        }
        let is_texture_progress = self.editor.as_ref().is_some_and(|editor| {
            editor
                .texture_progress_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_texture_progress {
            self.handle_texture_progress_window_event(event);
            return;
        }
        let is_tooltip = self.editor.as_ref().is_some_and(|editor| {
            editor
                .tooltip_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_tooltip {
            self.handle_tooltip_window_event(event);
            return;
        }
        let is_terraform = self.editor.as_ref().is_some_and(|editor| {
            editor
                .terraform_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_terraform {
            self.handle_terraform_window_event(event);
            return;
        }
        let is_shapes = self.editor.as_ref().is_some_and(|editor| {
            editor
                .shapes_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_shapes {
            self.handle_shapes_window_event(event);
            return;
        }
        let is_assistant = self.editor.as_ref().is_some_and(|editor| {
            editor
                .assistant_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_assistant {
            self.handle_assistant_window_event(event);
            return;
        }
        let is_element_config = self.editor.as_ref().is_some_and(|editor| {
            editor
                .element_config_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_element_config {
            self.handle_element_config_window_event(event);
            return;
        }
        #[cfg(feature = "profiling")]
        let is_profiler = self.editor.as_ref().is_some_and(|editor| {
            editor
                .profiler_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        #[cfg(feature = "profiling")]
        if is_profiler {
            self.handle_profiler_window_event(event);
            return;
        }
        let is_modal = self.editor.as_ref().is_some_and(|editor| {
            editor
                .modal_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_modal {
            self.handle_modal_window_event(event);
            return;
        }

        let is_main = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.window.id() == window_id);
        if !is_main {
            return;
        }

        if matches!(
            &event,
            WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::Moved(_)
                | WindowEvent::Occluded(false)
                | WindowEvent::Focused(true)
        ) {
            self.monitor_hz_checked_at = None;
        }

        // Al perder foco u ocultarse la ventana, soltar siempre el clip del cursor
        // antes de que egui pueda consumir el evento.
        if matches!(
            event,
            WindowEvent::Focused(false) | WindowEvent::Occluded(true)
        ) && let Some(editor) = self.editor.as_mut()
        {
            editor.engine_held_keys.clear();
            if let Some(engine) = editor.engine.as_mut() {
                engine.release_cursor_for_focus_loss();
            }
        }

        if matches!(event, WindowEvent::CloseRequested) {
            self.close_application();
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };

        // Escape cancela la colocación pendiente del emisor de partículas.
        if matches!(
            &event,
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == winit::event::ElementState::Pressed
                    && key.physical_key == winit::keyboard::KeyCode::Escape
        ) && (editor
            .app
            .right_sidebar
            .particles
            .pending_placement
            .is_some()
            || editor.app.right_sidebar.particles.awaiting_config)
        {
            editor.app.right_sidebar.particles.pending_placement = None;
            editor.app.right_sidebar.particles.awaiting_config = false;
            editor
                .app
                .push_log("[Partículas] Colocación cancelada", false);
        }
        // Escape closes the figures picker; while aiming, the engine takes it
        // and the picker comes back.
        if matches!(
            &event,
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == winit::event::ElementState::Pressed
                    && !key.repeat
                    && key.physical_key == winit::keyboard::KeyCode::Escape
        ) && editor.app.left_sidebar.shapes_window_open
            && !editor.app.left_sidebar.figure_placing
        {
            crate::editor::ui::shape_tool_modal::close_shapes_window(&mut editor.app);
        }

        // ESC es la ÚNICA salida del modo edición HUD (con precedencias):
        // dibujo de objeto en curso → lo cancela el motor al reenviar el ESC
        // (no sale); diálogo anidado abierto o texto en edición en el
        // viewport → egui/motor lo consumen primero (no sale); resto con
        // edición activa → `end_edit` completo. Cerrar ventanas (X) no sale
        // de edición: solo ESC (ver `hud_editor::close_for_placement`).
        // La decisión es pura y testeable (`hud_editor::hud_escape_action`).
        let is_escape_press = matches!(
            &event,
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == winit::event::ElementState::Pressed
                    && !key.repeat
                    && key.physical_key == winit::keyboard::KeyCode::Escape
        );
        if is_escape_press && !editor.app.preview_playing {
            let nested_open = editor.app.hud_editor.nested.is_some();
            let action = crate::editor::hud_editor::hud_escape_action(
                crate::editor::hud_editor::HudEscapeContext {
                    hud_edit_active: crate::editor::hud_editor::hud_edit_active(&editor.app),
                    object_draw_active: editor.app.hud_editor.object_draw_active,
                    nested_open,
                    text_editing: false,
                },
            );
            if action == crate::editor::hud_editor::HudEscapeAction::ExitHudEdit {
                crate::editor::hud_editor::end_edit(&mut editor.app);
                return;
            }
        }

        // En play embebido las teclas del sistema de menú del motor (TAB/ESC,
        // las `open_key` configuradas y la navegación con menú abierto) se
        // interceptan ANTES de alimentar egui: egui consume TAB en su
        // traversal de foco (enfoca el primer widget al pintar el frame
        // siguiente y, con un widget enfocado, `egui_wants_keyboard_input()`
        // bloquea el reenvío en `forward_input`), y con un widget enfocado
        // flechas/Enter/Espacio activarían widgets del editor. Con
        // precedencia del editor (modal, texto enfocado, edición HUD, atajo)
        // la tecla sigue el camino normal y `forward_input` no la reenvía.
        let play_menu_route = editor.play_menu_key_route_for(&event);
        if play_menu_route == PlayMenuKeyRoute::Intercept {
            editor.clear_editor_keyboard_focus();
            editor.forward_key_to_engine(&event);
            return;
        }

        if play_menu_route == PlayMenuKeyRoute::EditorOwns
            && matches!(
                &event,
                WindowEvent::KeyboardInput { event: key, .. }
                    if key.state == winit::event::ElementState::Pressed && !key.repeat
            )
        {
            log::info!(
                "[ui-menu] tecla de menú retenida por el editor (diálogo abierto, texto enfocado, edición de HUD o atajo)"
            );
        }

        let response = editor
            .egui_state
            .on_window_event(editor.window.as_ref(), &event);
        // NO se pide redraw aquí: `about_to_wait` ya programa uno por frame al
        // FPS objetivo. egui devuelve `repaint` en cada `CursorMoved`, así que
        // pedirlo por evento lanzaba un render completo de escena por cada
        // movimiento del mouse (CPU disparada e ignorando el límite de FPS).
        let _ = response.repaint;

        // Al motor solo le llega lo que ocurre dentro del viewport (o todo en play).
        editor.forward_input(
            &event,
            response.consumed,
            play_menu_route == PlayMenuKeyRoute::EditorOwns,
        );
        if response.consumed {
            return;
        }

        match event {
            WindowEvent::Occluded(occluded) => {
                editor.occluded = occluded;
                if !occluded {
                    editor.window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                // Restaurar llega con tamaño real: la ventana vuelve a ser
                // presentable aunque el `Occluded(false)` aún no haya llegado.
                if size.width > 0 && size.height > 0 {
                    editor.occluded = false;
                }
                if let Err(error) = editor.resize(size) {
                    log::error!("[editor] {error}");
                }
                editor.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = editor.window.inner_size();
                if let Err(error) = editor.resize(size) {
                    log::error!("[editor] {error}");
                }
                editor.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let _ = event_span.take();
                if let Err(error) = editor.render() {
                    log::error!("[editor] {error}");
                }
                let _sync =
                    super::frame_timing::event_span(super::frame_timing::EventClass::Window);
                editor.sync_particle_window(event_loop);
                editor.sync_modal_window(event_loop);
                editor.sync_dialog_window(event_loop);
                editor.sync_model_picker_window(event_loop);
                editor.sync_texture_progress_window(event_loop);
                editor.sync_tooltip_window(event_loop);
                editor.sync_terraform_window(event_loop);
                editor.sync_assistant_window(event_loop);
                editor.sync_element_config_window(event_loop);
                #[cfg(feature = "profiling")]
                editor.sync_profiler_window(event_loop);
            }
            _ => {}
        }
    }

    /// Mantiene el editor al FPS configurado por el proyecto: el motor en proceso
    /// necesita frames continuos y egui solo pide repintar cuando hay animaciones/cambios.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        super::frame_timing::note_loop_activity();
        self.poll_deferred_autosave();
        // La modal nativa de salida deja la acción aquí; el host la aplica una vez
        // por frame (mismo camino que los mensajes `exit_*`).
        if let Some(editor) = self.editor.as_mut()
            && std::mem::take(&mut editor.app.script_guard.resume_close)
        {
            self.close_application();
        }
        if let Some(action) = self
            .editor
            .as_ref()
            .and_then(|editor| editor.app.pending_exit_action)
        {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.pending_exit_action = None;
            }
            if self.apply_exit_action(action) {
                exit_editor_now(self.cli.temp_extract_dir.as_deref());
            }
        }
        let capture_pending = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.poll_pending_agent_screenshot());
        let capture_wake = || Instant::now() + Duration::from_millis(8);
        if self.editor.as_ref().is_some_and(|editor| editor.paused) {
            super::frame_timing::note_idle();
            event_loop.set_control_flow(if capture_pending {
                ControlFlow::WaitUntil(capture_wake())
            } else {
                ControlFlow::Wait
            });
            return;
        }
        // Minimizada/oculta y sin aux abiertas: dormir hasta el próximo evento
        // del OS (la restauración despierta con `Resized`/`Occluded`); sin este
        // gate cada frame intentaba presentar una surface que DWM no completa.
        // Con una aux abierta el temporizador sigue para repintarla a 30 FPS
        // (su propio `can_present` ya filtra sus redraws).
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.can_present() && !editor.has_aux_window())
        {
            super::frame_timing::note_idle();
            event_loop.set_control_flow(if capture_pending {
                ControlFlow::WaitUntil(capture_wake())
            } else {
                ControlFlow::Wait
            });
            return;
        }
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.can_present())
        {
            super::frame_timing::note_idle();
        }
        let now = Instant::now();
        if self.monitor_hz_checked_at.is_none() {
            if let Some(editor) = self.editor.as_ref() {
                self.monitor_hz = monitor_refresh_hz(editor.window.as_ref());
                self.monitor_max_hz = max_monitor_refresh_hz(editor.window.as_ref());
            }
            self.monitor_hz_checked_at = Some(now);
        }
        let monitor_hz = self.monitor_hz;
        if let Some(editor) = self.editor.as_mut() {
            editor.app.monitor_max_fps = self.monitor_max_hz;
        }
        // El limitador de la UI (`set_target_fps`) se aplica aquí; sin él el motor
        // recibiría `update()` a la frecuencia del monitor.
        let requested = {
            let raw = self.editor.as_ref().map_or(self.target_fps, |editor| {
                u64::from(editor.app.world.target_fps)
            });
            if raw == 0 { 0 } else { raw.clamp(1, 1000) }
        };
        if requested != self.target_fps {
            self.target_fps = requested;
            self.next_frame_at = now;
        }

        // «Sin límite» (0) se presenta como ilimitado, pero se acota al refresco
        // real del monitor actual para no renderizar frames que no se pueden mostrar.
        let effective_fps = if self.target_fps == 0 {
            u64::from(monitor_hz.max(1))
        } else {
            self.target_fps.max(1)
        };

        let frame_duration = Duration::from_nanos(1_000_000_000 / effective_fps);
        super::frame_timing::set_target_interval(frame_duration);
        if now >= self.next_frame_at {
            self.request_editor_redraw(event_loop);
            self.next_frame_at += frame_duration;
            if self.next_frame_at < now {
                self.next_frame_at = now + frame_duration;
            }
        }
        let wake = if capture_pending {
            self.next_frame_at.min(capture_wake())
        } else {
            self.next_frame_at
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
        super::frame_timing::note_wait_scheduled(wake);
    }
}
