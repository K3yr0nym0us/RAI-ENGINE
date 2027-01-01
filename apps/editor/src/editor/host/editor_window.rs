use super::*;

impl EditorWindow {
    pub(super) fn new(window: Arc<Window>, cli: Cli) -> Result<Self, String> {
        let mut options = if cli.context.is_3d() {
            VulkanOptions::three_d()
        } else {
            VulkanOptions::default()
        };
        // La capa se elige aqu├¡; el check ┬½Vulkan┬╗ solo deja la preferencia para
        // el pr├│ximo arranque.
        options.validation = Some(crate::editor::vulkan_debug::effective());
        let gpu = crate::editor::render::EditorGpu::new(window.as_ref(), options)?;

        let egui_ctx = egui::Context::default();
        crate::editor::theme::apply(&egui_ctx);
        crate::editor::theme::set_font_language(&egui_ctx, cli.locale);

        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(gpu.max_texture_dimension_2d() as usize),
        );

        let mut app = EditorApp::new(cli);
        // VRAM budget for the texture-upscale tiles (device-local heaps).
        app.texture_upscale.vram_mb =
            crate::editor::texture_upscale::vram_mb_from_gpu(&gpu.shared_gpu());

        Ok(Self {
            engine: None,
            gpu,
            egui_ctx,
            egui_state,
            app,
            paused: false,
            occluded: false,
            engine_held_buttons: Default::default(),
            engine_held_keys: Default::default(),
            pending_agent_screenshots: std::collections::VecDeque::new(),
            mcp_request_cache: crate::editor::mcp::idempotency::RequestCache::new(),
            modal_window: None,
            dialog_window: None,
            model_picker_window: None,
            texture_progress_window: None,
            tooltip_window: None,
            terraform_window: None,
            shapes_window: None,
            assistant_window: None,
            #[cfg(feature = "profiling")]
            profiler_window: None,
            element_config_window: None,
            particle_placement_active: false,
            play_ui_menu_open: false,
            window,
        })
    }

    /// Lanza la construcci├│n del motor del proyecto en un hilo aparte.
    pub(super) fn spawn_engine_loader(
        &mut self,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<(), String> {
        if self.app.cli.context.is_3d() {
            self.spawn_engine3d_loader(proxy)
        } else {
            self.spawn_engine2d_loader(proxy)
        }
    }

    /// Lanza la construcci├│n del motor 3D en un hilo aparte.
    ///
    /// El event loop sigue libre: la UI pinta el spinner y la consola recibe los
    /// `load_progress` del motor en vivo. Al terminar llega `UserEvent::EngineReady`.
    pub(super) fn spawn_engine3d_loader(
        &mut self,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<(), String> {
        let cli = self.app.cli.clone();
        // Explicit in-process startup config replaces process env mutation and is
        // installed before the engine threads spawn.
        let from_save = cli.project_dir.is_some();
        rai_engine_core::startup_config::configure(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: cli.extract_dir.clone(),
                start_from_save: from_save,
                build_dir: None,
            },
        );

        // El sink debe existir antes de construir el estado: la carga inicial ya emite eventos.
        let (sink_tx, sink_rx) = mpsc::channel::<rai_engine_3d::ipc::EngineEventSinkItem>();
        rai_engine_3d::ipc::install_event_sink(sink_tx);

        let events_proxy = proxy.clone();
        std::thread::Builder::new()
            .name("engine-events".into())
            .spawn(move || {
                for item in sink_rx {
                    match item {
                        rai_engine_3d::ipc::EngineEventSinkItem::Json(line) => {
                            // In-process: el editor consume el JSON por UserEvent.
                            // El launcher no interpreta eventos del motor; reenviarlos
                            // a stdout saturaba la consola.
                            if let Ok(value) = serde_json::from_str::<Value>(&line)
                                && events_proxy
                                    .send_event(UserEvent::EngineEvent(value))
                                    .is_err()
                            {
                                break;
                            }
                        }
                        rai_engine_3d::ipc::EngineEventSinkItem::SaveSnapshot(payload) => {
                            // Serialization, parsing and mirror extraction stay
                            // off the main thread.
                            let Ok(text) = serde_json::to_string(&*payload) else {
                                continue;
                            };
                            let Ok(scene) = serde_json::from_str::<Value>(&text) else {
                                continue;
                            };
                            let mirror = crate::editor::app::SaveSnapshotMirror::from_scene(&scene);
                            if events_proxy
                                .send_event(UserEvent::SaveSnapshot {
                                    scene: Box::new(scene),
                                    mirror: Box::new(mirror),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de eventos del motor: {error}"))?;

        let window = Arc::clone(&self.window);
        let gpu = self.gpu.shared_gpu();
        std::thread::Builder::new()
            .name("engine-init".into())
            .spawn(move || {
                let result = rai_engine_3d::engine::State::with_context(window, gpu);
                match result {
                    Ok(mut state) => {
                        state.embedded = true;
                        if from_save {
                            state.setup_empty_3d();
                            rai_engine_3d::ipc::send_event(
                                &rai_engine_3d::ipc::EngineEvent::Ready {
                                    gravity: state.physics.gravity_magnitude(),
                                },
                            );
                        } else {
                            state.setup_default_3d_scene();
                        }
                        state.warm_agent_snapshot();
                        let _ = proxy.send_event(UserEvent::EngineReady(Box::new(state)));
                    }
                    Err(error) => {
                        let _ = proxy.send_event(UserEvent::EngineFailed(error.message));
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de carga del motor: {error}"))?;

        Ok(())
    }

    /// Lanza la construcci├│n del motor 2D en un hilo aparte sobre el `SharedGpu` del editor.
    pub(super) fn spawn_engine2d_loader(
        &mut self,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<(), String> {
        let cli = self.app.cli.clone();
        rai_engine_core::startup_config::configure(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: cli.extract_dir.clone(),
                start_from_save: cli.project_dir.is_some(),
                build_dir: None,
            },
        );

        let (sink_tx, sink_rx) = mpsc::channel::<rai_engine_2d::ipc::EngineEventSinkItem>();
        rai_engine_2d::ipc::install_event_sink(sink_tx);

        let events_proxy = proxy.clone();
        std::thread::Builder::new()
            .name("engine2d-events".into())
            .spawn(move || {
                for item in sink_rx {
                    match item {
                        rai_engine_2d::ipc::EngineEventSinkItem::Json(line) => {
                            if let Ok(value) = serde_json::from_str::<Value>(&line)
                                && events_proxy
                                    .send_event(UserEvent::EngineEvent(value))
                                    .is_err()
                            {
                                break;
                            }
                        }
                        rai_engine_2d::ipc::EngineEventSinkItem::SaveSnapshot(payload) => {
                            let Ok(text) = serde_json::to_string(&*payload) else {
                                continue;
                            };
                            let Ok(scene) = serde_json::from_str::<Value>(&text) else {
                                continue;
                            };
                            let mirror = crate::editor::app::SaveSnapshotMirror::from_scene(&scene);
                            if events_proxy
                                .send_event(UserEvent::SaveSnapshot {
                                    scene: Box::new(scene),
                                    mirror: Box::new(mirror),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de eventos 2D: {error}"))?;

        let window = Arc::clone(&self.window);
        let gpu = self.gpu.shared_gpu();
        let project_dir = cli.project_dir.clone();
        let extract_dir = cli.extract_dir.clone();
        std::thread::Builder::new()
            .name("engine2d-init".into())
            .spawn(move || {
                let size = initial_viewport_size(window.as_ref());
                let result = (|| -> Result<_, String> {
                    let vulkan = Arc::new(
                        rai_engine_2d::vulkan::Vulkan2d::with_gpu(gpu)
                            .map_err(|error| error.to_string())?,
                    );
                    let mut state = rai_engine_2d::engine::State::with_vulkan(
                        Arc::clone(&window),
                        vulkan,
                        size,
                    )
                    .map_err(|error| error.message)?;
                    state.embedded = true;
                    state.setup_editor_project(project_dir.as_deref(), extract_dir.as_deref());
                    Ok(state)
                })();
                match result {
                    Ok(state) => {
                        rai_engine_2d::ipc::send_event(&rai_engine_2d::ipc::EngineEvent::Ready {
                            gravity: state.physics_2d.gravity_magnitude(),
                        });
                        let _ = proxy.send_event(UserEvent::Engine2dReady(Box::new(state)));
                    }
                    Err(message) => {
                        let _ = proxy.send_event(UserEvent::EngineFailed(message));
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de carga 2D: {error}"))?;
        Ok(())
    }

    /// The plugin is otherwise loaded only from its window, so a saved world
    /// would reopen without terrain or water. Its objects are saved entities:
    /// no new distribution must run when the terrain is ready.
    fn load_saved_worldgen(&mut self) {
        if !crate::editor::cli::has_saved_worldgen(&self.app.cli) {
            return;
        }
        let Some(path) = crate::editor::plugin_runtime::worldgen_library_path() else {
            self.app.push_log(
                "[Editor] El proyecto tiene un mundo generado y el plugin Generador de mundos no está instalado: no se muestran terreno ni agua".to_string(),
                true,
            );
            return;
        };
        self.app.worldgen.finish_handled = true;
        self.app.worldgen.library_path = Some(path.clone());
        self.app.send_engine(serde_json::json!({
            "cmd": "world_gen_set_library_path",
            "path": path,
        }));
    }

    /// Al abrir un proyecto el motor arranca con el mundo vac├¡o (`setup_empty_3d`)
    /// y espera un `set_scene` para montar la escena con el directorio extra├¡do.
    pub(super) fn mount_saved_scene(&self) {
        if let Some(command) = crate::editor::cli::saved_scene_command(&self.app.cli) {
            self.app.send_engine(command);
        }
    }

    /// El hilo de carga termin├│: el motor pasa a ser propiedad del editor.
    pub(super) fn attach_engine(&mut self, state: rai_engine_3d::engine::State) {
        self.engine = Some(InProcessEngine::Three(Box::new(
            rai_engine_3d::host::App::new_in_editor(state),
        )));
        self.app.engine_loading = false;
        self.app.engine_error = None;
        self.app.send_engine(serde_json::json!({
            "cmd": "set_language",
            "language": self.app.project_state.i18n.default_language.to_string(),
        }));
        self.load_saved_worldgen();
        self.mount_saved_scene();
        self.window.request_redraw();
    }

    /// El hilo de carga 2D termin├│: el motor pasa a ser propiedad del editor.
    pub(super) fn attach_engine2d(&mut self, state: rai_engine_2d::engine::State) {
        self.engine = Some(InProcessEngine::Two(Box::new(
            rai_engine_2d::host::App::new_in_editor(state),
        )));
        self.app.engine_loading = false;
        self.app.engine_error = None;
        self.app.send_engine(serde_json::json!({
            "cmd": "set_language",
            "language": self.app.project_state.i18n.default_language.to_string(),
        }));
        self.mount_saved_scene();
        self.window.request_redraw();
    }

    pub(super) fn fail_engine(&mut self, message: String) {
        log::error!("[editor] {message}");
        self.app.engine_loading = false;
        self.app.engine_error = Some(message.clone());
        self.app.status = EditorStatus::Error;
        self.app.push_log(format!("[Editor] {message}"), true);
        self.window.request_redraw();
    }

    /// Comando que debe llegar al motor en proceso.
    pub(super) fn handle_engine_command(&mut self, command: &Value) {
        let alive_before: Vec<u32> =
            if crate::editor::mcp::coordination::command_effect(command).scene_wide {
                self.engine
                    .as_ref()
                    .map(|engine| engine.entity_ids())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
        if let Some(engine) = self.engine.as_mut() {
            let mut command = command.clone();
            crate::editor::library_import::adopt(self.app.extract_dir.as_deref(), &mut command);
            engine.handle_command(&command);
        }
        self.app.note_engine_command(command, &alive_before);
        // Generar mundo fija el tama├▒o del mundo al del plugin; el panel lee
        // las caras nuevas del motor.
        if command.get("cmd").and_then(Value::as_str) == Some("world_gen_start")
            && let Some(radius) = self.engine.as_ref().and_then(InProcessEngine::world_radius)
        {
            self.app.world.set_faces(radius, radius, radius, radius);
        }
    }

    /// Limpia el foco de teclado de egui del editor: un bot├│n/sidebar que lo
    /// retiene captura flechas/Enter/Espacio y bloquea el teclado del juego.
    /// Se llama una vez por transici├│n a play (`preview_playing_changed`) y al
    /// interceptar una tecla de men├║; nunca por frame.
    pub(super) fn clear_editor_keyboard_focus(&mut self) {
        if let Some(id) = self.egui_ctx.memory(|memory| memory.focused()) {
            self.egui_ctx
                .memory_mut(|memory| memory.surrender_focus(id));
        }
    }

    /// Ruta de una tecla de la ventana principal en play embebido (ver
    /// `play_menu_key_route`): las precedencias se leen del estado actual ÔÇö
    /// play y men├║ abiertos los manda el motor/espejo, modal y texto los
    /// manda egui, la edici├│n HUD el espejo del editor.
    pub(super) fn play_menu_key_route_for(&self, event: &WindowEvent) -> PlayMenuKeyRoute {
        let WindowEvent::KeyboardInput {
            event: key_event,
            is_synthetic,
            ..
        } = event
        else {
            return PlayMenuKeyRoute::Normal;
        };
        if *is_synthetic {
            return PlayMenuKeyRoute::Normal;
        }
        let winit::keyboard::PhysicalKey::Code(code) = key_event.physical_key else {
            return PlayMenuKeyRoute::Normal;
        };
        let editor_shortcut = self
            .egui_ctx
            .input(|input| input.modifiers.ctrl || input.modifiers.command)
            && matches!(
                code,
                winit::keyboard::KeyCode::KeyS | winit::keyboard::KeyCode::KeyC
            );
        let ctx = PlayMenuKeyContext {
            preview: self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.is_preview_playing()),
            menu_open: self.play_ui_menu_open,
            hud_edit_active: crate::editor::hud_editor::hud_edit_active(&self.app),
            top_modal: self
                .egui_ctx
                .memory(|memory| memory.top_modal_layer().is_some()),
            native_modal_open: self.modal_window.is_some(),
            text_edit_focused: self.egui_ctx.text_edit_focused(),
            editor_shortcut,
        };
        let open_keys: Vec<String> = self
            .app
            .ui_screens
            .menu
            .iter()
            .map(|screen| screen.open_key.clone())
            .filter(|open_key| !open_key.is_empty())
            .collect();
        play_menu_key_route(code, ctx, &open_keys)
    }

    /// Reenv├¡a input a la escena cuando el puntero est├í en el viewport.
    /// `block_play_menu_key`: tecla de men├║ del motor con precedencia del
    /// editor ya resuelta en `window_event` (llega a egui, nunca al motor).
    pub(super) fn forward_input(
        &mut self,
        event: &WindowEvent,
        egui_consumed: bool,
        block_play_menu_key: bool,
    ) {
        let _input =
            super::frame_timing::gap_detail_span(super::frame_timing::GapDetail::EngineInput);
        // `response.consumed` es global: tambi├®n es true sobre el viewport vac├¡o. Solo
        // se bloquea si egui est├í usando el puntero o hay una capa flotante (modal,
        // popup, men├║) encima; si no, el motor debe recibir el input del viewport.
        //
        // Excepci├│n en play: el rat├│n sobre la superficie del juego es del motor.
        // Las ├íreas flotantes del editor siempre presentes en la ventana
        // (mascota/chat del asistente, sugerencias) pueden quedar sobre el
        // viewport en play, y el gate se tragaba entonces la pulsaci├│n y el
        // arrastre de los elementos de UI del juego (range/select): el motor
        // recib├¡a el down suelto de un click simple pero nunca el move
        // sostenido del arrastre. En preview los eventos de rat├│n no pasan
        // por el gate (ver `mouse_bypasses_egui_gate_in_preview`); egui sigue
        // recibiendo el evento por su camino normal.
        let mouse_release = ends_engine_press(&mut self.engine_held_buttons, event);
        let key_release = ends_engine_key_press(&mut self.engine_held_keys, event);
        if mouse_release || key_release {
            if let Some(engine) = self.engine.as_mut() {
                engine.handle_window_event(event.clone());
            }
            return;
        }
        let preview_early = self
            .engine
            .as_ref()
            .is_some_and(|engine| engine.is_preview_playing());
        if !mouse_bypasses_egui_gate_in_preview(preview_early, forward_event_kind(event))
            && egui_consumed
            && (self.egui_ctx.egui_is_using_pointer()
                || self
                    .egui_ctx
                    .pointer_latest_pos()
                    .and_then(|pos| self.egui_ctx.layer_id_at(pos))
                    .is_some_and(|layer| layer != egui::LayerId::background()))
        {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let pixels_per_point = self.egui_ctx.pixels_per_point();
        let viewport = self.app.viewport_rect;
        let preview = engine.is_preview_playing();

        let to_scene = |position: PhysicalPosition<f64>, rect: egui::Rect| {
            let offset_x = (rect.min.x * pixels_per_point).round();
            let offset_y = (rect.min.y * pixels_per_point).round();
            PhysicalPosition::new(position.x - offset_x as f64, position.y - offset_y as f64)
        };
        let inside = |position: PhysicalPosition<f64>| {
            viewport.is_some_and(|rect| {
                let min_x = rect.min.x * pixels_per_point;
                let min_y = rect.min.y * pixels_per_point;
                let max_x = rect.max.x * pixels_per_point;
                let max_y = rect.max.y * pixels_per_point;
                position.x >= min_x as f64
                    && position.x <= max_x as f64
                    && position.y >= min_y as f64
                    && position.y <= max_y as f64
            })
        };

        match event {
            WindowEvent::CursorMoved {
                device_id,
                position,
                ..
            } => {
                crate::editor::diagnostics::record_cursor(position.x, position.y);
                if !inside(*position) && !preview {
                    return;
                }
                let Some(rect) = viewport else { return };
                engine.handle_window_event(WindowEvent::CursorMoved {
                    device_id: *device_id,
                    position: to_scene(*position, rect),
                });
            }
            WindowEvent::CursorLeft { .. } => {
                engine.handle_window_event(event.clone());
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => {
                let cursor_inside = self
                    .app
                    .viewport_rect
                    .zip(self.egui_ctx.pointer_latest_pos())
                    .is_some_and(|(rect, position)| rect.contains(position));
                if !cursor_inside && !preview {
                    return;
                }
                if let WindowEvent::MouseInput {
                    state: winit::event::ElementState::Pressed,
                    button,
                    ..
                } = event
                {
                    self.engine_held_buttons.insert(*button);
                }
                engine.handle_window_event(event.clone());
            }
            WindowEvent::Focused(focused) => {
                if !*focused {
                    self.engine_held_keys.clear();
                }
                // El foco debe llegar siempre al motor: de ├®l depende liberar el cursor.
                engine.handle_window_event(event.clone());
            }
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_) => {
                // Tecla de men├║ del motor con precedencia del editor (modal,
                // texto enfocado, edici├│n HUD, atajo): egui ya la proces├│ y
                // al motor no llega. Sin precedencia ni se llega aqu├¡: en
                // `window_event` se intercept├│ antes de alimentar egui.
                if block_play_menu_key {
                    return;
                }
                // ESC no sale del play (solo F2): es el toggle del menú UI
                // del juego, as├¡ que en play SIN edici├│n HUD se reenv├¡a siempre
                // (el motor abre si est├í cerrado y cierra si est├í abierto). Con
                // edici├│n HUD activa, el ESC es del editor (dibujo ÔåÆ anidados ÔåÆ
                // texto ÔåÆ salir de edici├│n) y no llega al motor como toggle.
                // egui recibi├│ el evento antes (on_window_event), as├¡ que
                // modales y texto conservan su ESC.
                let escape_in_play = preview
                    && matches!(
                        event,
                        WindowEvent::KeyboardInput { event: key_event, .. }
                            if key_event.physical_key
                                == winit::keyboard::PhysicalKey::Code(
                                    winit::keyboard::KeyCode::Escape,
                                )
                    );
                if escape_in_play && crate::editor::hud_editor::hud_edit_active(&self.app) {
                    return;
                }
                if self.egui_ctx.egui_wants_keyboard_input() && !escape_in_play {
                    return;
                }
                record_engine_key_event(&mut self.engine_held_keys, event);
                engine.handle_window_event(event.clone());
            }
            _ => {}
        }

        let _ = egui_consumed;
    }

    /// Reenvía una tecla al motor registrando su pulsación/soltura para que el
    /// release correspondiente siempre llegue aunque egui tome el foco después.
    pub(super) fn forward_key_to_engine(&mut self, event: &WindowEvent) {
        record_engine_key_event(&mut self.engine_held_keys, event);
        if let Some(engine) = self.engine.as_mut() {
            engine.handle_window_event(event.clone());
        }
    }

    pub(super) fn device_motion(&mut self, delta_x: f64, delta_y: f64) {
        let _input =
            super::frame_timing::gap_detail_span(super::frame_timing::GapDetail::EngineInput);
        if let Some(engine) = self.engine.as_mut() {
            engine.handle_device_motion(delta_x as f32, delta_y as f32);
        }
    }

    pub(super) fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), String> {
        self.gpu.resize(size)
    }

    /// Minimizada, ocluida o 0├ù0: no se presenta (ver `main_can_present`).
    pub(super) fn can_present(&self) -> bool {
        main_can_present(
            self.occluded,
            self.window.is_minimized().unwrap_or(false),
            self.window.inner_size(),
        )
    }

    /// ┬┐Hay alguna ventana aux abierta que deba seguir repintando aunque la
    /// principal est├® minimizada (su loop la mantiene a 30 FPS)?
    pub(super) fn has_aux_window(&self) -> bool {
        #[cfg(feature = "profiling")]
        {
            self.modal_window.is_some()
                || self.dialog_window.is_some()
                || self.model_picker_window.is_some()
                || self.texture_progress_window.is_some()
                || self.tooltip_window.is_some()
                || self.terraform_window.is_some()
                || self.shapes_window.is_some()
                || self.assistant_window.is_some()
                || self.element_config_window.is_some()
                || self.profiler_window.is_some()
        }
        #[cfg(not(feature = "profiling"))]
        {
            self.modal_window.is_some()
                || self.dialog_window.is_some()
                || self.model_picker_window.is_some()
                || self.texture_progress_window.is_some()
                || self.tooltip_window.is_some()
                || self.terraform_window.is_some()
                || self.shapes_window.is_some()
                || self.assistant_window.is_some()
                || self.element_config_window.is_some()
        }
    }

    pub(super) fn render(&mut self) -> Result<(), String> {
        if self.paused || !self.can_present() {
            return Ok(());
        }
        super::frame_timing::begin_frame();
        let camera_flying = self
            .engine
            .as_ref()
            .is_some_and(InProcessEngine::is_editor_camera_flying);
        let quiet = self.app.engine_loading
            || self.app.scene_loading
            || self.app.status == EditorStatus::Starting
            || self.occluded
            || !self.window.has_focus();
        let EditorWindow {
            engine,
            gpu,
            egui_ctx,
            egui_state,
            app,
            paused: _,
            occluded: _,
            modal_window: _,
            dialog_window: _,
            model_picker_window: _,
            texture_progress_window: _,
            tooltip_window: _,
            terraform_window: _,
            shapes_window: _,
            assistant_window: _,
            #[cfg(feature = "profiling")]
                profiler_window: _,
            element_config_window: _,
            particle_placement_active: _,
            play_ui_menu_open: _,
            engine_held_buttons: _,
            engine_held_keys: _,
            pending_agent_screenshots: _,
            mcp_request_cache: _,
            window,
        } = self;

        // Puffin is off by default: sync capturing with the toggle and
        // flush the previous frame's scopes once per rendered frame.
        #[cfg(feature = "profiling")]
        {
            puffin::set_scopes_on(app.show_profiling);
            if app.show_profiling {
                puffin::GlobalProfiler::lock().new_frame();
            }
        }

        if let Some(engine) = engine.as_mut() {
            let _logic = super::frame_timing::span(super::frame_timing::Stage::Logic);
            // Los comandos de la UI se aplican siempre, incluso pausado, para que
            // los botones sigan respondiendo (play, debug, guardar, etc.).
            {
                use super::frame_timing::{Stage, span};
                crate::editor_profile_scope!("editor/host_commands");
                let mut pending: Vec<Value> = app.pending_engine.borrow_mut().drain(..).collect();
                {
                    let _commands = span(Stage::LogicCommands);
                    crate::editor::blueprint_inheritance::process_commands(app, &mut pending);
                }
                let inherited = std::mem::take(&mut app.blueprint_sync_commands);
                for mut command in inherited.into_iter().chain(pending) {
                    {
                        let _commands = span(Stage::LogicCommands);
                        crate::editor::library_import::adopt(
                            app.extract_dir.as_deref(),
                            &mut command,
                        );
                    }
                    let alive_before = {
                        let _commands = span(Stage::LogicCommands);
                        if crate::editor::mcp::coordination::command_effect(&command).scene_wide {
                            engine.entity_ids()
                        } else {
                            Vec::new()
                        }
                    };
                    if command.get("cmd").and_then(Value::as_str) == Some("export_save_snapshot") {
                        let _save = span(Stage::LogicSaveSnapshot);
                        engine.handle_command(&command);
                    } else {
                        let _engine_command = span(Stage::LogicEngineCommands);
                        engine.handle_command(&command);
                    }
                    let _commands = span(Stage::LogicCommands);
                    app.note_engine_command(&command, &alive_before);
                }
            }

            // Once per picked figure, after its ghost exists. The cursor stays
            // free; Wayland cannot warp it, hence the ignored error.
            if std::mem::take(&mut app.left_sidebar.viewport_cursor_warp)
                && let Some(viewport) = app.viewport_rect
            {
                let (cursor, scene) = super::viewport_centre(viewport, egui_ctx.pixels_per_point());
                let _ = window.set_cursor_position(cursor);
                engine.point_cursor_at(scene);
            }

            {
                let _update =
                    super::frame_timing::span(super::frame_timing::Stage::LogicEngineUpdate);
                crate::editor_profile_scope!("editor/tick");
                engine.tick();
                engine.frame_update();
            }
            // M├®tricas en caliente: se leen del motor cada frame, no del evento
            // `debug_metrics` (1 Hz). CPU sigue viniendo de ese evento porque
            // muestrearlo con sysinfo en cada frame es demasiado costoso.
            crate::editor_profile_scope!("editor/host_metrics");
            let _metrics = super::frame_timing::span(super::frame_timing::Stage::LogicMetrics);
            if let Some((fps, frame_ms, draws, bodies, gpu_percent, water)) =
                engine.live_frame_metrics()
            {
                let metrics = app
                    .metrics
                    .get_or_insert_with(crate::editor::app::DebugMetrics::default);
                metrics.fps = fps;
                metrics.frame_time_ms = frame_ms;
                metrics.draw_calls = u64::from(draws);
                metrics.physics_bodies = u64::from(bodies);
                if gpu_percent.is_some() {
                    metrics.gpu_percent = gpu_percent;
                }
                // B9: copia barata por frame (campos, sin muestreo). `None`
                // (2D o sin celdas) deja los contadores a 0 y el overlay oculta
                // la fila.
                let water = water.unwrap_or_default();
                metrics.water_steps = water.solves;
                metrics.water_cells = water.cells as u64;
                metrics.water_mesh_vertices = water.mesh_vertices as u64;
                metrics.water_mesh_indices = water.mesh_indices as u64;
            }
            // Posici├│n de c├ímara en caliente para la p├¡ldora del viewport: se
            // lee tras tick/frame_update (mismo frame que el render), como las
            // m├®tricas, para que siga a la ├│rbita/pan/zoom sin lag de eventos.
            app.camera_position = engine.live_camera_position();
        }

        // Rect del frame anterior como fallback: el layout de egui se conoce al
        // terminar de construir la UI, y el build de este mismo frame devuelve
        // el rect vigente (el que la escena usa para componer el HUD); este solo
        // cubre un build que no haya dejado rect.
        let viewport = app.viewport_rect;
        // `about_to_wait` es el ├║nico que marca el siguiente frame: pedir otro redraw aqu├¡
        // saltaba el `WaitUntil` y el loop corr├¡a a la frecuencia del monitor (200 Hz).
        {
            crate::editor_profile_scope!("editor/render");
            // Cursor de resize sobre las esquinas del HUD en edici├│n (solo
            // dentro del viewport; fuera manda el cursor normal de egui).
            let hud_resize_cursor = engine.as_ref().and_then(|e| e.hud_resize_cursor());
            let result = gpu.render(
                window.as_ref(),
                egui_ctx,
                egui_state,
                |ui| {
                    if let Some(icon) = hud_resize_cursor
                        && ui.ctx().pointer_latest_pos().is_some_and(|pos| {
                            app.viewport_rect.is_some_and(|rect| rect.contains(pos))
                        })
                    {
                        ui.ctx().set_cursor_icon(icon);
                    }
                    app.ui(ui);
                    // Rect que ESTE layout dej├│ en el CentralPanel: la escena
                    // lo usa en este mismo frame (nunca el del anterior), as├¡ el
                    // HUD se recompone al instante ante cambios de rect sin
                    // resize (sidebars, consola) o durante un resize continuo.
                    app.viewport_rect
                },
                engine.as_mut(),
                viewport,
            );
            super::frame_timing::end_frame(camera_flying, quiet);
            result?;
        }
        Ok(())
    }
}
