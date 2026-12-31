use std::collections::HashSet;
use std::sync::Arc;

use gilrs::{Button as GamepadButton, EventType as GamepadEventType, Gilrs};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId};

use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent};
use rai_engine_core::surface::SurfacePresentError;

use super::input::{gamepad_menu_key, map_gamepad_control_key, monitor_refresh_hz};

impl super::App {
    /// Current save snapshot serialized as the editor's `save_snapshot_ready`
    /// scene payload.
    pub fn save_snapshot_value(&self) -> Option<serde_json::Value> {
        let state = self.state.as_ref()?;
        serde_json::to_value(state.save_snapshot_payload()).ok()
    }
}

impl ApplicationHandler<EngineCommand> for super::App {
    /// Llamado al iniciar (y al volver de suspensión en móvil).
    /// Aquí creamos la ventana y el estado Vulkan.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        // Atributos base
        let mut attrs = Window::default_attributes()
            .with_title("RAI-ENGINE - Viewport")
            .with_window_icon(rai_engine_core::platform::app_window_icon());

        attrs = attrs
            .with_inner_size(winit::dpi::LogicalSize::new(1280u32, 720u32))
            .with_decorations(true);

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("No se pudo crear la ventana"),
        );

        match crate::engine2d::engine::State::new(Arc::clone(&window)) {
            Ok(mut state) => {
                // Build de juego: si hay `build.json` junto al ejecutable, su
                // payload manda y la partida arranca directamente en play.
                let built_game = state.try_load_built_game();
                crate::engine2d::ipc::send_event(&EngineEvent::Ready {
                    gravity: state.physics_2d.gravity_magnitude(),
                });
                self.state = Some(state);
                if built_game {
                    self.handle_command(EngineCommand::Common(
                        EngineCommandCommon::SetPreviewPlaying { playing: true },
                    ));
                }
            }
            Err(e) => {
                log::error!("Inicialización GPU fallida: {e}");
                crate::engine2d::ipc::send_event(&EngineEvent::Error { message: e.message });
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, cmd: EngineCommand) {
        // El IPC thread envió un comando vía EventLoopProxy — procesar de inmediato.
        if matches!(cmd, EngineCommand::Common(EngineCommandCommon::Shutdown)) {
            event_loop.exit();
            return;
        }
        if let EngineCommand::Common(EngineCommandCommon::SetTargetFps { fps }) = &cmd {
            self.target_fps = if *fps == 0 { 0 } else { (*fps).clamp(1, 1000) };
            self.next_frame_at = std::time::Instant::now();
        }
        // When entering game mode, automatically focus the engine window
        // so keyboard/mouse input is captured without requiring a manual click.
        let entering_play = matches!(
            cmd,
            EngineCommand::Common(EngineCommandCommon::SetPreviewPlaying { playing: true })
        );
        let exiting_play = matches!(
            cmd,
            EngineCommand::Common(EngineCommandCommon::SetPreviewPlaying { playing: false })
        );

        if let Some(state) = self.state.as_mut() {
            // Capturar antes del comando: `handle_command` ya voltea el estado.
            let was_playing = exiting_play && state.is_preview_playing();
            state.handle_command(cmd);
            if entering_play {
                state.window().focus_window();
            }
            if was_playing {
                // Espejo de la rama ESC en `handle_event`: sin esto, una tecla
                // mantenida al parar por comando (p. ej. F2 con W pulsada)
                // quedaba pegada en `keyboard_mouse_pressed` para el siguiente play.
                self.keyboard_mouse_pressed.clear();
                self.gamepad_pressed.clear();
                self.ui_menu_mouse_pressed = false;
                state.clear_all_on_keep_horizontal_blocks();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        self.handle_event(Some(event_loop), event);
    }
    /// Llamado cuando winit ha procesado todos los eventos pendientes del ciclo actual.
    /// Es el único lugar correcto para pedir el siguiente frame en modo Poll.
    /// Usando WaitUntil capamos al FPS objetivo y el CPU puede dormir entre frames.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // El cap real vive en `State::target_fps` (también lo actualiza `import_scene`).
        let fps_limit = self
            .state
            .as_ref()
            .map(|s| s.target_fps)
            .unwrap_or(self.target_fps);

        let now = std::time::Instant::now();
        if let Some(state) = self.state.as_mut() {
            if state.is_preview_playing() {
                if let Some(gilrs) = self.gilrs.as_mut() {
                    while let Some(evt) = gilrs.next_event() {
                        match evt.event {
                            GamepadEventType::ButtonPressed(button, _) => {
                                self.gamepad_pressed.insert(button);
                                if state.ui_menu_open() {
                                    if let Some(key) = gamepad_menu_key(button) {
                                        state.handle_ui_menu_key(key);
                                    }
                                } else if button == GamepadButton::Start
                                    && state.ui_menu_open_key("ESC").is_some()
                                {
                                    state.handle_ui_menu_key("ESC");
                                } else if let Some(control_key) = map_gamepad_control_key(button) {
                                    state.dispatch_on_press("gamepad", control_key);
                                    state.dispatch_on_keep_key_down(control_key);
                                }
                            }
                            GamepadEventType::ButtonReleased(button, _) => {
                                self.gamepad_pressed.remove(&button);
                                if !state.ui_menu_open()
                                    && let Some(control_key) = map_gamepad_control_key(button)
                                {
                                    state.dispatch_on_keep_key_up("gamepad", control_key);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            } else {
                self.keyboard_mouse_pressed.clear();
                self.gamepad_pressed.clear();
                state.clear_all_on_keep_horizontal_blocks();
            }
        }

        if self
            .state
            .as_mut()
            .is_some_and(|state| std::mem::take(&mut state.game_menu.quit_requested))
        {
            event_loop.exit();
        }

        // «Sin límite» (0) se acota al refresco del monitor actual para evitar
        // renderizar frames que no se pueden mostrar.
        let effective_fps = if fps_limit == 0 {
            let hz = self
                .state
                .as_ref()
                .map(|state| monitor_refresh_hz(state.window()))
                .unwrap_or(60);
            u64::from(hz.max(1))
        } else {
            fps_limit.max(1)
        };
        let frame_duration = std::time::Duration::from_nanos(1_000_000_000 / effective_fps);

        if now >= self.next_frame_at {
            if let Some(state) = &self.state {
                state.window().request_redraw();
            }
            // Calcular el próximo tick desde el tiempo objetivo, no desde `now`,
            // para evitar drift acumulado si un frame tardó más de lo esperado.
            self.next_frame_at += frame_duration;
            // Si nos retrasamos más de un frame, resincronizar para evitar
            // ráfagas de frames de recuperación.
            if self.next_frame_at < now {
                self.next_frame_at = now + frame_duration;
            }
        }
        // Dormir hasta el próximo frame en lugar de hacer busy-wait
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame_at));
    }
}

impl super::App {
    /// Host del editor: el `State` ya existe y comparte el `SharedGpu` de la ventana.
    pub fn new_in_editor(state: crate::engine2d::engine::State) -> Self {
        Self {
            state: Some(state),
            mouse_right: false,
            mouse_middle: false,
            last_cursor: None,
            left_click_pos: None,
            right_click_pos: None,
            gizmo_drag_axis: None,
            gizmo_drag_start: None,
            ctrl_held: false,
            shift_held: false,
            player_ui_left_press: None,
            ui_menu_mouse_pressed: false,
            keyboard_mouse_pressed: HashSet::new(),
            gilrs: Gilrs::new().ok(),
            gamepad_pressed: HashSet::new(),
            touches: HashSet::new(),
            next_frame_at: std::time::Instant::now(),
            target_fps: 0,
        }
    }

    /// Procesa un evento de input; el editor traduce el cursor al rect del viewport.
    pub fn handle_window_event(&mut self, event: WindowEvent) {
        self.handle_event(None, event);
    }

    /// Avanza simulación e input de play sin renderizar (el render lo decide el editor).
    pub fn frame_update(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if state.is_preview_playing() && !state.ui_menu_open() {
            for control_key in &self.keyboard_mouse_pressed {
                state.dispatch_on_keep_frame("keyboard_mouse", control_key);
            }
            for button in &self.gamepad_pressed {
                if let Some(control_key) = map_gamepad_control_key(*button) {
                    state.dispatch_on_keep_frame("gamepad", control_key);
                }
            }
        }
        if state.is_preview_playing() {
            if let Some(gilrs) = self.gilrs.as_mut() {
                while let Some(evt) = gilrs.next_event() {
                    match evt.event {
                        GamepadEventType::ButtonPressed(button, _) => {
                            self.gamepad_pressed.insert(button);
                            if state.ui_menu_open() {
                                if let Some(key) = gamepad_menu_key(button) {
                                    state.handle_ui_menu_key(key);
                                }
                            } else if button == GamepadButton::Start
                                && state.ui_menu_open_key("ESC").is_some()
                            {
                                state.handle_ui_menu_key("ESC");
                            } else if let Some(control_key) = map_gamepad_control_key(button) {
                                state.dispatch_on_press("gamepad", control_key);
                                state.dispatch_on_keep_key_down(control_key);
                            }
                        }
                        GamepadEventType::ButtonReleased(button, _) => {
                            self.gamepad_pressed.remove(&button);
                            if !state.ui_menu_open()
                                && let Some(control_key) = map_gamepad_control_key(button)
                            {
                                state.dispatch_on_keep_key_up("gamepad", control_key);
                            }
                        }
                        _ => {}
                    }
                }
            }
        } else {
            self.keyboard_mouse_pressed.clear();
            self.gamepad_pressed.clear();
            state.clear_all_on_keep_horizontal_blocks();
        }
        state.update();
        let quit = std::mem::take(&mut state.game_menu.quit_requested);
        if state.ui_menu_open() {
            // El menú es modal: no aplica input de juego sostenido.
            self.keyboard_mouse_pressed.clear();
            self.gamepad_pressed.clear();
        }
        // In the editor "Quit game" just stops the preview.
        if quit {
            self.handle_command(EngineCommand::Common(
                EngineCommandCommon::SetPreviewPlaying { playing: false },
            ));
        }
    }

    /// Graba la escena en el `FrameTarget` del editor (swapchain compartido).
    pub fn render_scene(
        &mut self,
        frame: &rai_engine_vulkan::FrameTarget,
    ) -> Result<(), SurfacePresentError> {
        let Some(state) = self.state.as_mut() else {
            return Ok(());
        };
        state.set_viewport_size(winit::dpi::PhysicalSize::new(
            frame.extent.width,
            frame.extent.height,
        ));
        state.render_into(frame)
    }

    /// Métricas instantáneas del motor para el overlay del editor.
    pub fn live_frame_metrics(&self) -> Option<(f32, f32, u32, u32, Option<f32>)> {
        self.state.as_ref().map(|state| state.live_frame_metrics())
    }

    /// Centro instantáneo de la cámara ortográfica activa (x, y) para la
    /// píldora del editor; `None` si no hay cámara 2D activa.
    pub fn live_camera_position(&self) -> Option<[f32; 2]> {
        self.state
            .as_ref()
            .and_then(|state| state.camera_2d.as_ref())
            .map(|camera| [camera.x, camera.y])
    }

    /// Alive entity ids of the active scene, excluding internal `__` ghosts.
    pub fn entity_ids(&self) -> Vec<u32> {
        let Some(state) = self.state.as_ref() else {
            return Vec::new();
        };
        state
            .world
            .entities()
            .iter()
            .copied()
            .filter(|&id| {
                state
                    .world
                    .get::<crate::engine2d::ecs::NameComponent>(id)
                    .is_none_or(|name| !name.name.starts_with("__"))
            })
            .collect()
    }

    /// Despacha un comando ya parseado (el editor lo usa in-process).
    pub fn handle_command(&mut self, cmd: EngineCommand) {
        let exiting_play = matches!(
            cmd,
            EngineCommand::Common(EngineCommandCommon::SetPreviewPlaying { playing: false })
        );
        if let Some(state) = self.state.as_mut() {
            let was_playing = exiting_play && state.is_preview_playing();
            state.handle_command(cmd);
            if was_playing {
                self.ui_menu_mouse_pressed = false;
                self.keyboard_mouse_pressed.clear();
                self.gamepad_pressed.clear();
            }
        }
    }
    pub fn is_preview_playing(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.is_preview_playing())
    }

    /// Esquina de resize HUD bajo el puntero (el editor la traduce a cursor).
    pub fn player_ui_resize_handle_at_pointer(
        &self,
    ) -> Option<rai_engine_core::player_ui::PlayerUiResizeHandle> {
        let state = self.state.as_ref()?;
        let (px, py) = self.last_cursor?;
        state.player_ui_resize_handle_at(px, py)
    }
}
