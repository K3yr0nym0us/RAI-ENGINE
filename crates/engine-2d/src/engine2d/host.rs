use std::collections::HashSet;
use std::sync::Arc;

use gilrs::{Button as GamepadButton, EventType as GamepadEventType, Gilrs};

use winit::{
    application::ApplicationHandler,
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent};
use rai_engine_core::platform::query_shift_held_os;
use rai_engine_core::surface::SurfacePresentError;

// ---------------------------------------------------------------------------
// Consulta de Ctrl en el OS (sin depender del foco de ventana del motor)
// ---------------------------------------------------------------------------

/// Usamos GetAsyncKeyState para consultar el estado real del Ctrl
/// sin depender del foco de ventana. Esto evita el bug de "toggle" que ocurre
/// cuando la ventana del motor pierde el foco (p. ej. al hacer click en una
/// ventana modal del editor) y el keyup de Control nunca llega al viewport.
#[cfg(target_os = "windows")]
fn query_ctrl_held_os() -> bool {
    // SAFETY: GetAsyncKeyState es seguro de llamar en cualquier contexto Win32.
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LCONTROL, VK_RCONTROL,
        };
        let left = (GetAsyncKeyState(VK_LCONTROL.0 as i32) as u16 & 0x8000) != 0;
        let right = (GetAsyncKeyState(VK_RCONTROL.0 as i32) as u16 & 0x8000) != 0;
        left || right
    }
}

#[cfg(not(target_os = "windows"))]
fn query_ctrl_held_os() -> bool {
    false
}

/// Convierte un `KeyCode` de winit a la string de control usada en los bindings.
///
/// Usa el nombre del variant (via Debug) para mapear automáticamente cualquier tecla
/// de letra (KeyA-KeyZ → "A"-"Z") y dígito (Digit0-Digit9 → "0"-"9") sin necesitar
/// actualizar este archivo al agregar nuevas teclas en el frontend.
fn map_keyboard_control_key(code: KeyCode) -> Option<String> {
    let debug = format!("{code:?}");

    // Letras: "KeyA" → "A", "KeyZ" → "Z"
    if let Some(letter) = debug.strip_prefix("Key")
        && letter.len() == 1
        && letter.as_bytes()[0].is_ascii_alphabetic()
    {
        return Some(letter.to_uppercase());
    }

    // Dígitos: "Digit0" → "0", "Digit9" → "9"
    if let Some(digit) = debug.strip_prefix("Digit")
        && digit.len() == 1
        && digit.as_bytes()[0].is_ascii_digit()
    {
        return Some(digit.to_string());
    }

    // Teclas especiales con nombre distinto al variant
    match code {
        KeyCode::Space => Some("SPACE".to_string()),
        KeyCode::Tab => Some("TAB".to_string()),
        KeyCode::Escape => Some("ESC".to_string()),
        KeyCode::Enter => Some("ENTER".to_string()),
        KeyCode::ArrowUp => Some("UP".to_string()),
        KeyCode::ArrowDown => Some("DOWN".to_string()),
        KeyCode::ArrowLeft => Some("LEFT".to_string()),
        KeyCode::ArrowRight => Some("RIGHT".to_string()),
        KeyCode::ControlLeft | KeyCode::ControlRight => Some("CTRL".to_string()),
        KeyCode::ShiftLeft | KeyCode::ShiftRight => Some("SHIFT".to_string()),
        KeyCode::AltLeft | KeyCode::AltRight => Some("ALT".to_string()),
        _ => None,
    }
}

fn map_mouse_control_key(button: MouseButton) -> Option<&'static str> {
    match button {
        MouseButton::Left => Some("MOUSE_LEFT"),
        MouseButton::Right => Some("MOUSE_RIGHT"),
        MouseButton::Middle => Some("MOUSE_MIDDLE"),
        _ => None,
    }
}

fn map_gamepad_control_key(button: GamepadButton) -> Option<&'static str> {
    match button {
        GamepadButton::South => Some("A"),
        GamepadButton::East => Some("B"),
        GamepadButton::West => Some("X"),
        GamepadButton::North => Some("Y"),
        GamepadButton::LeftTrigger => Some("LB"),
        GamepadButton::RightTrigger => Some("RB"),
        GamepadButton::LeftTrigger2 => Some("LT"),
        GamepadButton::RightTrigger2 => Some("RT"),
        GamepadButton::Select => Some("BACK"),
        GamepadButton::Start => Some("START"),
        GamepadButton::LeftThumb => Some("L3"),
        GamepadButton::RightThumb => Some("R3"),
        GamepadButton::DPadUp => Some("D-UP"),
        GamepadButton::DPadDown => Some("D-DOWN"),
        GamepadButton::DPadLeft => Some("D-LEFT"),
        GamepadButton::DPadRight => Some("D-RIGHT"),
        _ => None,
    }
}

const ENTITY_CLICK_DRAG_THRESHOLD_PX: f32 = 5.0;

// ---------------------------------------------------------------------------
// Estructura principal de la aplicación winit
// ---------------------------------------------------------------------------
pub struct App {
    state: Option<crate::engine2d::engine::State>,
    // ── Navegación del editor
    mouse_right: bool,  // botón derecho  → pan
    mouse_middle: bool, // botón central  → pan
    last_cursor: Option<(f32, f32)>,
    // Picking con click izquierdo
    left_click_pos: Option<(f32, f32)>, // posición al presionar
    /// Press derecho durante edición: si se suelta sin arrastrar (no panea),
    /// abre la modal de propiedades de la entidad bajo el cursor.
    right_click_pos: Option<(f32, f32)>,
    // Drag de gizmo
    gizmo_drag_axis: Option<usize>, // eje activo (0=X,1=Y)
    gizmo_drag_start: Option<Vec<crate::engine2d::engine::types::EntityTransformSnapshot>>,
    // Teclas modificadoras
    ctrl_held: bool, // Ctrl izquierdo o derecho presionado
    shift_held: bool,
    player_ui_left_press: Option<(f32, f32)>,
    /// Ratón izquierdo pulsado sobre el menú abierto (bloquea el hover).
    ui_menu_mouse_pressed: bool,
    keyboard_mouse_pressed: HashSet<String>,
    // Input de mando (gamepad)
    gilrs: Option<Gilrs>,
    gamepad_pressed: HashSet<GamepadButton>,
    // Frame rate cap: tiempo objetivo del próximo frame (evita busy loop)
    next_frame_at: std::time::Instant,
    target_fps: u64,
}

fn monitor_refresh_hz(window: &winit::window::Window) -> u32 {
    window
        .current_monitor()
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .map(|millihertz| ((millihertz as f64 / 1000.0).round() as u32).max(1))
        .unwrap_or(60)
}

impl ApplicationHandler<EngineCommand> for App {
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
                                    match button {
                                        GamepadButton::DPadUp => {
                                            state.handle_ui_menu_key("UP");
                                        }
                                        GamepadButton::DPadDown => {
                                            state.handle_ui_menu_key("DOWN");
                                        }
                                        GamepadButton::South => {
                                            state.handle_ui_menu_key("ENTER");
                                        }
                                        GamepadButton::East => {
                                            state.handle_ui_menu_key("ESC");
                                        }
                                        _ => {}
                                    }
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

impl App {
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
                                match button {
                                    GamepadButton::DPadUp => {
                                        state.handle_ui_menu_key("UP");
                                    }
                                    GamepadButton::DPadDown => {
                                        state.handle_ui_menu_key("DOWN");
                                    }
                                    GamepadButton::South => {
                                        state.handle_ui_menu_key("ENTER");
                                    }
                                    GamepadButton::East => {
                                        state.handle_ui_menu_key("ESC");
                                    }
                                    _ => {}
                                }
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
        if state.ui_menu_open() {
            // El menú es modal: no aplica input de juego sostenido.
            self.keyboard_mouse_pressed.clear();
            self.gamepad_pressed.clear();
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

    /// Cuerpo común del event loop standalone y del host del editor.
    fn handle_event(&mut self, event_loop: Option<&ActiveEventLoop>, event: WindowEvent) {
        let Some(state) = self.state.as_mut() else {
            return;
        };

        // ── Eventos de ventana ───────────────────────────────────────────────
        match event {
            WindowEvent::CloseRequested => {
                if let Some(event_loop) = event_loop {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                state.resize(size);
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                let _ = state.player_ui_text_ime_commit(&text);
            }
            // ── Input de ratón para editor 2D ─────────────────────────────────
            WindowEvent::MouseInput {
                button,
                state: btn_state,
                ..
            } => {
                let pressed = btn_state == ElementState::Pressed;
                if state.is_preview_playing() && state.ui_menu_open() {
                    if button == MouseButton::Left {
                        if pressed {
                            // Los elementos comunes (range/select/radio/
                            // text input) capturan antes que el menú de
                            // botones; si ninguno reclama el click, sigue
                            // el flujo de botones de siempre.
                            let common_consumed = self
                                .last_cursor
                                .is_some_and(|cur| state.ui_common_mouse_down(cur.0, cur.1));
                            if !common_consumed {
                                self.ui_menu_mouse_pressed = true;
                                if let Some(cur) = self.last_cursor {
                                    state.menu_mouse_down_at(cur.0, cur.1);
                                }
                            }
                        } else {
                            self.ui_menu_mouse_pressed = false;
                            let common_consumed = self
                                .last_cursor
                                .is_some_and(|cur| state.ui_common_mouse_up(cur.0, cur.1));
                            if !common_consumed {
                                if let Some(cur) = self.last_cursor {
                                    state.menu_click_at(cur.0, cur.1);
                                } else {
                                    state.clear_ui_menu_pressed();
                                }
                            }
                        }
                    }
                    return;
                }
                if state.is_preview_playing()
                    && let Some(control_key) = map_mouse_control_key(button)
                {
                    if pressed {
                        if let Some(cur) = self.last_cursor {
                            state.set_play_mouse_px(cur.0, cur.1);
                        }
                        self.keyboard_mouse_pressed.insert(control_key.to_string());
                        state.dispatch_on_press("keyboard_mouse", control_key);
                        state.dispatch_on_keep_key_down(control_key);
                    } else {
                        self.keyboard_mouse_pressed.remove(control_key);
                        state.dispatch_on_keep_key_up("keyboard_mouse", control_key);
                    }
                }
                // Un click derecho (sin arrastre) conserva `last_cursor` para que
                // el siguiente click en el mismo punto también abra propiedades.
                let mut keep_cursor_after_click = false;
                match button {
                    MouseButton::Left => {
                        if state.is_preview_playing() {
                            self.left_click_pos = None;
                            self.gizmo_drag_axis = None;
                            state.set_active_gizmo_axis(None);
                            state.set_snap_hint_visible(false);
                            return;
                        }
                        if state.player_ui_edit_active {
                            if let Some(cur) = self.last_cursor {
                                if pressed {
                                    state.player_ui_mouse_down(cur.0, cur.1);
                                    self.player_ui_left_press = Some(cur);
                                } else if let Some(start) = self.player_ui_left_press.take() {
                                    state.player_ui_mouse_up(cur.0, cur.1, start.0, start.1);
                                }
                            }
                            self.left_click_pos = None;
                            self.gizmo_drag_axis = None;
                            self.gizmo_drag_start = None;
                            state.set_active_gizmo_axis(None);
                            state.set_snap_hint_visible(false);
                            return;
                        }
                        if pressed {
                            // En modo quick_build_place los clicks son capturados por la herramienta;
                            // no se deben seleccionar entidades ni activar el gizmo.
                            let is_quick_build = matches!(
                                state.active_tool,
                                crate::engine2d::config_2d::ActiveTool::QuickBuildPlace { .. }
                            );

                            // Comprobar si el click es sobre un eje del gizmo.
                            // Se omite en modo pivot/quick_build para no robar el click al handler.
                            if let Some(cur) = self.last_cursor {
                                let axis = if state.pivot_edit_mode.is_none() && !is_quick_build {
                                    state.pick_gizmo_axis_2d(cur.0, cur.1)
                                } else {
                                    None
                                };
                                self.gizmo_drag_axis = axis;
                                if axis.is_some() {
                                    state.set_active_gizmo_axis(axis);
                                    state.set_snap_hint_visible(state.camera_2d.is_some());
                                    let selected_ids: Vec<u32> =
                                        if !state.selected_entities.is_empty() {
                                            state.selected_entities.clone()
                                        } else {
                                            state.selected_entity.into_iter().collect()
                                        };
                                    let mut snapshots: Vec<
                                        crate::engine2d::engine::types::EntityTransformSnapshot,
                                    > = Vec::new();
                                    for sel_id in selected_ids {
                                        if let Some(t) = state
                                            .world
                                            .get::<crate::engine2d::ecs::Transform>(sel_id)
                                        {
                                            snapshots.push((
                                                sel_id,
                                                t.position.to_array(),
                                                [
                                                    t.rotation.x,
                                                    t.rotation.y,
                                                    t.rotation.z,
                                                    t.rotation.w,
                                                ],
                                                t.scale.to_array(),
                                            ));
                                        }
                                    }
                                    self.gizmo_drag_start = Some(snapshots);
                                }
                            }
                            if self.gizmo_drag_axis.is_none() {
                                state.set_snap_hint_visible(false);
                            }
                            if self.gizmo_drag_axis.is_none() {
                                // Guardar posición inicial del click izquierdo para picking normal
                                self.left_click_pos = self.last_cursor;
                            }
                        } else {
                            if self.gizmo_drag_axis.is_some() {
                                // Fin del drag de gizmo
                                self.gizmo_drag_axis = None;
                                state.set_active_gizmo_axis(None);
                                state.set_snap_hint_visible(false);
                                if let Some(start_snapshots) = self.gizmo_drag_start.take() {
                                    let mut changed_snapshots: Vec<
                                        crate::engine2d::engine::types::EntityTransformSnapshot,
                                    > = Vec::new();
                                    for (id, pos, rot, scl) in start_snapshots {
                                        if let Some(t) =
                                            state.world.get::<crate::engine2d::ecs::Transform>(id)
                                        {
                                            let changed = t.position.to_array() != pos
                                                || [
                                                    t.rotation.x,
                                                    t.rotation.y,
                                                    t.rotation.z,
                                                    t.rotation.w,
                                                ] != rot
                                                || t.scale.to_array() != scl;
                                            if changed {
                                                changed_snapshots.push((id, pos, rot, scl));
                                            }
                                        }
                                    }
                                    if !changed_snapshots.is_empty() {
                                        if changed_snapshots.len() == 1 {
                                            let (id, pos, rot, scl) = changed_snapshots[0];
                                            state.push_undo_transform(id, pos, rot, scl);
                                        } else {
                                            state.push_undo_transforms(changed_snapshots);
                                        }
                                    }
                                }
                            } else {
                                // Al soltar: si no hubo arrastre, disparar picking
                                if let (Some(start), Some(cur)) =
                                    (self.left_click_pos, self.last_cursor)
                                {
                                    let dx = (cur.0 - start.0).abs();
                                    let dy = (cur.1 - start.1).abs();
                                    if dx < ENTITY_CLICK_DRAG_THRESHOLD_PX
                                        && dy < ENTITY_CLICK_DRAG_THRESHOLD_PX
                                    {
                                        // Consultar el estado real del Ctrl al momento del click.
                                        // Usar query_ctrl_held_os() (GetAsyncKeyState) como fuente
                                        // autoritativa del OS, sin releer state.ctrl_held que podría
                                        // estar obsoleto si la ventana perdió el foco y el keyup no llegó.
                                        let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                                        state.ctrl_held = ctrl_active;
                                        if state.pivot_edit_mode.is_some() {
                                            state.handle_pivot_click_2d(cur.0, cur.1);
                                        } else if !state.handle_tool_click_2d(cur.0, cur.1) {
                                            state.pick_entity_2d(cur.0, cur.1);
                                        }
                                    }
                                }
                            }
                            self.left_click_pos = None;
                        }
                    }
                    MouseButton::Right => {
                        // Clic derecho sobre un elemento HUD en edición: abre
                        // su mini-modal en el editor (evento IPC), sin drag
                        // ni pan. Solo dentro de un elemento HUD manda.
                        if pressed
                            && state.player_ui_edit_active
                            && !state.is_preview_playing()
                            && self.last_cursor.is_some_and(|cur| {
                                state.player_ui_right_click_element(cur.0, cur.1)
                            })
                        {
                            self.right_click_pos = None;
                            return;
                        }
                        if pressed {
                            // Solo en edición (en play el RMB es control del juego):
                            // armamos un posible click derecho para abrir propiedades.
                            let arm = !state.is_preview_playing() && !state.player_ui_edit_active;
                            self.right_click_pos = if arm { self.last_cursor } else { None };
                        }
                        self.mouse_right = pressed;
                        // Fin de pan: notificar posición actual de la cámara 2D
                        if !pressed && let Some(cam2d) = &state.camera_2d {
                            crate::engine2d::ipc::send_event(&EngineEvent::Camera2dUpdated {
                                x: cam2d.x,
                                y: cam2d.y,
                                half_h: cam2d.half_h,
                            });
                        }
                        // Click derecho sin arrastre sobre una entidad → seleccionar y
                        // abrir su modal de propiedades.
                        if !pressed && !state.is_preview_playing() && !state.player_ui_edit_active {
                            keep_cursor_after_click = self.right_click_pos.is_some();
                            if let (Some(start), Some(cur)) =
                                (self.right_click_pos.take(), self.last_cursor)
                            {
                                let dx = (cur.0 - start.0).abs();
                                let dy = (cur.1 - start.1).abs();
                                if dx < ENTITY_CLICK_DRAG_THRESHOLD_PX
                                    && dy < ENTITY_CLICK_DRAG_THRESHOLD_PX
                                    && let Some(id) = state.entity_at_pixel_2d(cur.0, cur.1)
                                {
                                    state.pick_entity_2d(cur.0, cur.1);
                                    crate::engine2d::ipc::send_event(
                                        &EngineEvent::EntityPropertiesOpen { id },
                                    );
                                }
                            }
                        }
                    }
                    MouseButton::Middle => {
                        self.mouse_middle = pressed;
                    }
                    _ => {}
                }
                if !pressed
                    && matches!(button, MouseButton::Right | MouseButton::Middle)
                    && !keep_cursor_after_click
                {
                    self.last_cursor = None;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cur = (position.x as f32, position.y as f32);
                if state.player_ui_edit_active
                    && (state.player_ui_text_drag.is_some() || state.player_ui_object_draw_active())
                {
                    let shift_active = self.shift_held || query_shift_held_os();
                    self.shift_held = shift_active;
                    state.shift_held = shift_active;
                    // Authoritative, not sticky: `self.ctrl_held || OS`
                    // written back here could never clear if a Ctrl keyup
                    // was lost (modal/text-field focus), snapping every drag.
                    let ctrl_active = rai_engine_core::platform::ctrl_snap_active(
                        query_ctrl_held_os(),
                        self.ctrl_held,
                    );
                    self.ctrl_held = ctrl_active;
                    state.ctrl_held = ctrl_active;
                    state.player_ui_mouse_move(cur.0, cur.1);
                    self.last_cursor = Some(cur);
                    return;
                }
                if state.ui_menu_open() && state.is_preview_playing() {
                    // Arrastrando un range común: el valor sigue al cursor.
                    if state.ui_common_mouse_move_drag(cur.0, cur.1) {
                        self.last_cursor = Some(cur);
                        return;
                    }
                    if self.ui_menu_mouse_pressed {
                        // Pulsado: hover/foco quedan en el botón de la
                        // pulsación hasta soltar; el click se resuelve
                        // en `menu_click_at` con la posición de soltar.
                        self.last_cursor = Some(cur);
                        return;
                    }
                    state.menu_hover_at(cur.0, cur.1);
                    self.last_cursor = Some(cur);
                    return;
                }
                if state.is_preview_playing() {
                    if let Some(cur) = self.last_cursor {
                        state.set_play_mouse_px(cur.0, cur.1);
                    }
                    self.gizmo_drag_axis = None;
                    self.gizmo_drag_start = None;
                    state.set_active_gizmo_axis(None);
                    state.set_snap_hint_visible(false);
                }
                if state.camera_2d.is_some() && !state.is_preview_playing() {
                    // Usar OS query directa: evita que state.ctrl_held obsoleto se propague.
                    let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                    state.ctrl_held = ctrl_active;
                    state.update_tool_overlay_cursor_2d(cur.0, cur.1);
                }
                if let Some((lx, ly)) = self.last_cursor {
                    let dx = cur.0 - lx;
                    let dy = cur.1 - ly;
                    // Si el RMB se movió, fue pan y no un click derecho.
                    if let Some((sx, sy)) = self.right_click_pos
                        && ((cur.0 - sx).abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX
                            || (cur.1 - sy).abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX)
                    {
                        self.right_click_pos = None;
                    }
                    if !state.is_preview_playing() {
                        if let Some(axis) = self.gizmo_drag_axis {
                            // Drag de gizmo: mover entidad en el plano 2D.
                            // OS query directa para snap: independiente del foco de ventana.
                            let snap = self.ctrl_held || query_ctrl_held_os();
                            state.drag_gizmo_2d(cur.0, cur.1, lx, ly, axis, snap);
                        } else if self.mouse_right {
                            let (vw, vh) = {
                                let s = state.size();
                                (s.width as f32, s.height as f32)
                            };
                            if let Some(cam2d) = &mut state.camera_2d {
                                cam2d.pan(dx, dy, vw, vh);
                            }
                        } else if self.mouse_middle {
                            state.camera.pan(dx, dy);
                        }
                    }
                }
                // Hover: solo cuando no se está arrastrando
                if !state.is_preview_playing()
                    && !state.player_ui_edit_active
                    && !self.mouse_right
                    && !self.mouse_middle
                    && self.gizmo_drag_axis.is_none()
                {
                    let is_quick_build = matches!(
                        state.active_tool,
                        crate::engine2d::config_2d::ActiveTool::QuickBuildPlace { .. }
                    );
                    if !is_quick_build {
                        state.update_hover_2d(cur.0, cur.1);
                    }
                }
                self.last_cursor = Some(cur);
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key,
                        state: key_state,
                        repeat,
                        text,
                        ..
                    },
                ..
            } => {
                let pressed = key_state == ElementState::Pressed;
                let PhysicalKey::Code(code) = physical_key else {
                    return;
                };
                if state.is_preview_playing() && !state.player_ui_edit_active {
                    // Un text input común enfocado captura el tecleo
                    // antes que el menú de botones y que el juego.
                    if state.ui_menu_text_input_focused() {
                        if pressed
                            && !repeat
                            && let Some(key) = map_keyboard_control_key(code)
                        {
                            let _ = state
                                .handle_ui_common_text_key(&key, text.as_ref().map(|s| s.as_str()));
                        }
                        return;
                    }
                    if let Some(key) = map_keyboard_control_key(code) {
                        if pressed && !repeat && state.handle_ui_menu_key(&key) {
                            return;
                        }
                        if !pressed && state.ui_menu_open() {
                            return;
                        }
                    } else if state.ui_menu_open() {
                        return;
                    }
                }
                if state.player_ui_edit_key_input(code, pressed, repeat) {
                    return;
                }
                if state.player_ui_text_key_input(
                    code,
                    pressed,
                    repeat,
                    text.as_ref().map(|s| s.as_str()),
                ) {
                    return;
                }
                if state.is_preview_playing()
                    && let Some(control_key) = map_keyboard_control_key(code)
                {
                    if pressed {
                        // Insertar siempre para que on_keep_frame la procese cada frame.
                        // on_press y key_down solo se disparan en el borde (no repeat).
                        self.keyboard_mouse_pressed.insert(control_key.clone());
                        if !repeat {
                            state.dispatch_on_press("keyboard_mouse", &control_key);
                            state.dispatch_on_keep_key_down(&control_key);
                        }
                    } else {
                        self.keyboard_mouse_pressed.remove(&control_key);
                        state.dispatch_on_keep_key_up("keyboard_mouse", &control_key);
                    }
                }
                match code {
                    KeyCode::ControlLeft | KeyCode::ControlRight => {
                        self.ctrl_held = pressed;
                        state.ctrl_held = pressed;
                    }
                    KeyCode::ShiftLeft | KeyCode::ShiftRight => {
                        self.shift_held = pressed;
                        state.shift_held = pressed;
                        if !pressed && state.player_ui_edit_active {
                            state.player_ui_on_shift_released();
                        }
                    }
                    KeyCode::KeyZ if pressed && !repeat => {
                        let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                        if ctrl_active {
                            state.handle_command(EngineCommand::Common(EngineCommandCommon::Undo));
                        }
                    }
                    KeyCode::KeyY if pressed && !repeat => {
                        let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                        if ctrl_active {
                            state.handle_command(EngineCommand::Common(EngineCommandCommon::Redo));
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::Focused(false) => {
                self.keyboard_mouse_pressed.clear();
                self.gamepad_pressed.clear();
                // Sin foco no llega el soltar: sin esto el pressed
                // del menú quedaría colgado.
                self.ui_menu_mouse_pressed = false;
                state.clear_ui_menu_pressed();
                state.clear_all_on_keep_horizontal_blocks();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.05,
                };
                if let Some(cam2d) = &mut state.camera_2d {
                    // Zoom ortográfico: reducir/aumentar half_h
                    cam2d.half_h = (cam2d.half_h - scroll * 0.5).clamp(1.0, 50.0);
                    crate::engine2d::ipc::send_event(&EngineEvent::Camera2dUpdated {
                        x: cam2d.x,
                        y: cam2d.y,
                        half_h: cam2d.half_h,
                    });
                } else {
                    state.camera.zoom(scroll);
                }
            }
            WindowEvent::RedrawRequested => {
                if event_loop.is_none() {
                    return;
                }
                // on_keep: ejecutar cada frame mientras la tecla/botón esté sostenido.
                // on_press ya se ejecutó en el evento KeyboardInput/MouseInput (una sola vez).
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
                state.update();
                if state.ui_menu_open() {
                    self.keyboard_mouse_pressed.clear();
                    self.gamepad_pressed.clear();
                }
                match state.render() {
                    Ok(_) => {}
                    Err(SurfacePresentError::Reconfigure) => {
                        let size = state.size();
                        state.resize(size);
                    }
                    Err(SurfacePresentError::SkipFrame) => {}
                    Err(SurfacePresentError::Validation) => {}
                }
                // NO llamar request_redraw() aquí: lo hace about_to_wait con WaitUntil.
                // Hacerlo aquí + ControlFlow::Poll crea un busy loop que consume CPU al 100%.
            }
            _ => {}
        }
    }
}
pub fn run() {
    // Logs van a stderr; IPC usa stdout. Capas ajustables en el editor o con
    // RAI_LOG_LAYERS en el motor autónomo.
    rai_engine_core::logging::init(rai_engine_core::logging::LogLayers::default());

    // `--build-dir <ruta>` (o `--build-dir=<ruta>`): raíz de un build de juego
    // (carpeta con `build.json`) cuando no vive junto al ejecutable.
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = if arg == "--build-dir" {
            args.next()
        } else {
            arg.strip_prefix("--build-dir=").map(str::to_string)
        };
        if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
            // SAFETY: se fija antes de crear el event loop y el hilo IPC; ningún
            // otro hilo lee el entorno todavía.
            unsafe { std::env::set_var("RAI_BUILD_DIR", value) };
        }
    }

    // Canal IPC: hilo stdin → event loop vía EventLoopProxy (despierta el loop inmediatamente)
    let event_loop = EventLoop::<EngineCommand>::with_user_event()
        .build()
        .expect("No se pudo crear EventLoop");
    let proxy = event_loop.create_proxy();
    crate::engine2d::ipc::start_ipc_thread(proxy);

    // ControlFlow se gestiona dinámicamente en about_to_wait con WaitUntil(next_frame).
    // NO usar Poll aquí: Poll + request_redraw en RedrawRequested = busy loop al 100% CPU.

    log::info!("Modo standalone (GPU: Vulkan)");

    let mut app = App {
        state: None,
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
        next_frame_at: std::time::Instant::now(),
        target_fps: 0,
    };
    event_loop
        .run_app(&mut app)
        .expect("Error en el event loop");
}
