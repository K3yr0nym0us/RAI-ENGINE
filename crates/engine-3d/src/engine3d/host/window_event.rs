use gilrs::{Button as GamepadButton, EventType as GamepadEventType};
use rai_engine_core::player_ui::game_menu::GameMenuHost;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::KeyCode;
use winit::window::CursorGrabMode;

use crate::engine3d::config_3d::editor_viewport_controls;
use crate::engine3d::config_3d::plane_tool_rotate_dbg;
use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent};
use rai_engine_core::platform::{query_ctrl_held_os, query_shift_held_os};
use rai_engine_core::player_ui::game_menu::MenuSetting;

use super::app_state::App;
use super::drag::{
    ENTITY_CLICK_DRAG_THRESHOLD_PX, EntityDragMode, cancel_entity_grab, clear_entity_drag_fields,
    finish_entity_drag_fields, finish_entity_grab_confirm, rotation_drag_active,
    set_viewport_transform_constraint, try_begin_entity_drag_at_press, try_begin_entity_grab,
    try_promote_left_click_to_entity_drag,
};
use super::input::{
    is_plane_tool_rotate_key, key_code_from_physical, map_gamepad_control_key,
    map_keyboard_control_key, map_mouse_control_key, qe_rotate_key,
};
use super::input_injection::{play_game_key, play_menu_key};

impl App {
    /// Movimiento relativo del ratón (DeviceEvent::MouseMotion) durante play.
    pub fn handle_device_motion(&mut self, delta_x: f32, delta_y: f32) {
        if !self.cursor_captured {
            return;
        }
        let Some((delta_x, delta_y)) = self.filter_device_motion(delta_x, delta_y) else {
            return;
        };
        if let Some(state) = self.state.as_mut() {
            if state.is_play_controller_active() {
                state.apply_fps_mouse_look(delta_x, delta_y);
            } else if self.editor_fly_capture && self.mouse_right && !state.is_preview_playing() {
                // Con el cursor capturado usamos el movimiento relativo, como
                // en play: el cursor se mantiene fijo y nunca llega al borde.
                state.editor_fly_look(delta_x, delta_y);
                // `CursorGrabMode::Locked` inmoviliza el cursor, así que
                // `CursorMoved` no puede ver la órbita: acumulamos el
                // movimiento relativo para descartar el click derecho al
                // arrastrar (igual que el umbral de `CursorMoved`).
                self.right_click_motion.0 += delta_x;
                self.right_click_motion.1 += delta_y;
                if self.right_click_motion.0.abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX
                    || self.right_click_motion.1.abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX
                {
                    self.right_click_pos = None;
                }
            }
        }
    }

    /// Avanza simulación e input de play sin renderizar (el render lo decide el host).
    pub fn frame_update(&mut self) {
        let menu_open = self
            .state
            .as_ref()
            .is_some_and(crate::engine3d::engine::State::ui_menu_open);
        if menu_open && self.cursor_captured {
            self.release_cursor_for_dialog();
            self.menu_cursor_released = true;
        } else if !menu_open && self.menu_cursor_released {
            self.menu_cursor_released = false;
            if let Some(state) = self.state.take() {
                if state.is_preview_playing() && state.is_play_controller_active() {
                    self.capture_cursor_for_preview(&state);
                }
                self.state = Some(state);
            }
        }
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if state.is_preview_playing() && !state.ui_menu_open() {
            let interaction_held = self
                .keyboard_mouse_pressed
                .iter()
                .any(|key| state.interaction_key_matches_target(key));
            state.set_interaction_held(interaction_held);
            for control_key in &self.keyboard_mouse_pressed {
                state.dispatch_on_keep_frame("keyboard_mouse", control_key);
            }
            for button in &self.gamepad_pressed {
                if let Some(control_key) = map_gamepad_control_key(*button) {
                    state.dispatch_on_keep_frame("gamepad", control_key);
                }
            }
        }
        state.poll_texture_tier_job();
        state.poll_figure_textures();
        state.poll_and_advance_model_preloads(
            crate::engine3d::config_3d::static_model_cache::MODEL_GPU_PARTS_PER_FRAME,
        );
        state.update();
        if !state.embedded
            && state
                .game_menu
                .settings
                .get(MenuSetting::FpsLimit)
                .is_some()
        {
            self.target_fps = state.target_fps;
        }
        let quit = std::mem::take(&mut state.game_menu.quit_requested);
        if state.ui_menu_open() {
            // El menú es modal: no aplica movimiento ni vuelo del jugador.
            self.keyboard_mouse_pressed.clear();
            self.gamepad_pressed.clear();
        } else if state.is_play_controller_active() {
            let inputs = state.play_controller_effective_inputs(&self.keyboard_mouse_pressed);
            state.apply_play_controller_keyboard(&inputs, state.delta_time);
        } else if state.editor_fly_active() {
            // WASD/Space/C para recorrer el mapa en edición.
            state.apply_editor_fly_input(&self.editor_keys, state.delta_time);
        }
        self.release_injected_taps();
        self.run_scene_commands();
        if quit {
            self.quit_game();
        }
    }

    /// "Quit game": a built game closes, the editor preview just stops playing.
    fn quit_game(&mut self) {
        if self.state.as_ref().is_some_and(|state| state.embedded) {
            self.handle_command(EngineCommand::Common(
                EngineCommandCommon::SetPreviewPlaying { playing: false },
            ));
        } else {
            self.quit_requested = true;
        }
    }

    /// Input de mando y limpieza de teclas al salir de play. Una vez por frame.
    pub fn tick(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if state.is_preview_playing() {
            if state.is_play_controller_active() {
                state.clear_play_controller_script_frame();
            }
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
                                    GamepadButton::East | GamepadButton::Start => {
                                        state.handle_ui_menu_key("ESC");
                                    }
                                    GamepadButton::DPadLeft => {
                                        state.handle_ui_menu_key("LEFT");
                                    }
                                    GamepadButton::DPadRight => {
                                        state.handle_ui_menu_key("RIGHT");
                                    }
                                    GamepadButton::LeftTrigger => {
                                        state.handle_ui_menu_key("PAGE_PREVIOUS");
                                    }
                                    GamepadButton::RightTrigger => {
                                        state.handle_ui_menu_key("PAGE_NEXT");
                                    }
                                    _ => {}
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
            self.injected_taps.clear();
            self.gamepad_pressed.clear();
        }
    }

    /// Procesa un evento de ventana. Devuelve `true` si la ventana pidió cerrarse.
    pub fn handle_window_event(&mut self, event: WindowEvent) -> bool {
        // El avance de simulación se separa del render: el editor renderiza la escena en
        // su propio command buffer y el host standalone lo hace en `render_standalone`.
        if matches!(event, WindowEvent::RedrawRequested) {
            self.frame_update();
            return self.quit_requested;
        }
        let mut release_cursor_on_focus_loss = false;
        let mut recapture_cursor_on_focus_gain = false;

        #[cfg(target_os = "linux")]
        if matches!(
            &event,
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                ..
            }
        ) {
            self.reset_x11_mouse_filter();
        }

        {
            let Some(state) = self.state.as_mut() else {
                return false;
            };

            // HUD egui del juego: reenvía el evento a su propio ctx solo
            // con menú abierto o edición HUD; el dispatch de juego no cambia.
            state.egui_hud_on_window_event(&event);

            // ── Eventos de ventana ───────────────────────────────────────────────
            match event {
                WindowEvent::Touch(touch) => {
                    use crate::engine3d::touch_controls::{
                        self, TouchEvent, TouchLayout, TouchPhase,
                    };
                    let size = state.window().inner_size();
                    let layout = TouchLayout::new(size.width as f32, size.height as f32);
                    let phase = match touch.phase {
                        winit::event::TouchPhase::Started => TouchPhase::Started,
                        winit::event::TouchPhase::Moved => TouchPhase::Moved,
                        winit::event::TouchPhase::Ended => TouchPhase::Ended,
                        winit::event::TouchPhase::Cancelled => TouchPhase::Cancelled,
                    };
                    let ev = TouchEvent {
                        id: touch.id,
                        phase,
                        x: touch.location.x as f32,
                        y: touch.location.y as f32,
                    };
                    // remember pre-state
                    let was_jump = self
                        .touch_controls
                        .pressed
                        .contains(&touch_controls::TouchAction::Jump);
                    let was_action = self
                        .touch_controls
                        .pressed
                        .contains(&touch_controls::TouchAction::Action);
                    let was_pause = self.touch_controls.pause_requested;
                    touch_controls::apply_touch_event(&mut self.touch_controls, layout, ev);
                    if self.touch_controls.pause_requested && !was_pause {
                        if let Some(menu) = state.ui_menu_open_key("ESC") {
                            state.toggle_ui_menu(&menu);
                        }
                        self.touch_controls.pause_requested = false;
                        // clear movement on pause toggle
                        self.keyboard_mouse_pressed.remove("A");
                        self.keyboard_mouse_pressed.remove("D");
                        self.keyboard_mouse_pressed.remove("W");
                        self.keyboard_mouse_pressed.remove("S");
                        return false;
                    }
                    // When menu is open, let egui handle the touch (it already received it).
                    if state.ui_menu_open() {
                        return false;
                    }
                    let is_jump = self
                        .touch_controls
                        .pressed
                        .contains(&touch_controls::TouchAction::Jump);
                    let is_action = self
                        .touch_controls
                        .pressed
                        .contains(&touch_controls::TouchAction::Action);
                    if is_jump && !was_jump {
                        state.dispatch_on_press("keyboard_mouse", "SPACE");
                        state.dispatch_on_keep_key_down("SPACE");
                    }
                    if !is_jump && was_jump {
                        state.dispatch_on_keep_key_up("keyboard_mouse", "SPACE");
                    }
                    if is_action && !was_action {
                        state.dispatch_on_press("keyboard_mouse", "E");
                        state.dispatch_on_keep_key_down("E");
                    }
                    if !is_action && was_action {
                        state.dispatch_on_keep_key_up("keyboard_mouse", "E");
                    }
                    // Look delta.
                    let (dx, dy) = touch_controls::take_look_delta(&mut self.touch_controls);
                    if dx != 0.0 || dy != 0.0 {
                        state.apply_fps_mouse_look(dx, dy);
                    }
                    // Movement keys synth.
                    let (mx, my) = touch_controls::movement_axes(&self.touch_controls);
                    let set_key =
                        |pressed: &mut std::collections::HashSet<String>, key: &str, on: bool| {
                            if on {
                                pressed.insert(key.to_string());
                            } else {
                                pressed.remove(key);
                            }
                        };
                    set_key(&mut self.keyboard_mouse_pressed, "A", mx < 0.0);
                    set_key(&mut self.keyboard_mouse_pressed, "D", mx > 0.0);
                    set_key(&mut self.keyboard_mouse_pressed, "W", my > 0.0);
                    set_key(&mut self.keyboard_mouse_pressed, "S", my < 0.0);
                    return false;
                }
                WindowEvent::CloseRequested => {
                    return true;
                }
                WindowEvent::Resized(size) => {
                    state.resize(size);
                }
                WindowEvent::Ime(Ime::Commit(text)) => {
                    let _ = state.player_ui_text_ime_commit(&text);
                }
                // ── Input de ratón para cámara orbital ───────────────────────────
                WindowEvent::MouseInput {
                    button,
                    state: btn_state,
                    ..
                } => {
                    let pressed = btn_state == ElementState::Pressed;
                    if state.is_preview_playing() && state.ui_menu_open() {
                        // Side buttons can be bound while a row waits for a key.
                        if pressed
                            && state.game_menu.capturing.is_some()
                            && matches!(button, MouseButton::Right | MouseButton::Middle)
                            && let Some(control_key) = map_mouse_control_key(button)
                        {
                            state.handle_ui_menu_key(control_key);
                        }
                        // El HUD egui del juego ya recibió el evento (arriba,
                        // antes de este match) y resuelve clicks/valores
                        // desde su Response: el host no hace hit-test propio
                        // ni despacha el ratón al juego con el menú abierto.
                        return false;
                    }
                    if pressed && !state.is_preview_playing() {
                        // El motor comparte la ventana del editor, pero una ventana modal
                        // (AlwaysOnTop) puede quedarse con el foco: hasta recuperarlo, ni
                        // WASD ni los atajos del editor (G, R, Numpad-.) llegan al motor.
                        state.window().focus_window();
                    }
                    if state.is_preview_playing()
                        && let Some(control_key) =
                            map_mouse_control_key(button).and_then(|key| state.remap_play_key(key))
                    {
                        let control_key = control_key.as_str();
                        if pressed {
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
                                clear_entity_drag_fields(
                                    &mut self.entity_drag,
                                    &mut self.entity_drag_start,
                                    state,
                                );
                                return false;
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
                                clear_entity_drag_fields(
                                    &mut self.entity_drag,
                                    &mut self.entity_drag_start,
                                    state,
                                );
                                return false;
                            }
                            if pressed {
                                if self.entity_grab.is_some() {
                                    finish_entity_grab_confirm(&mut self.entity_grab, state);
                                    self.left_click_pos = None;
                                    return false;
                                }
                                // En modo quick_build_place los clicks son capturados por la herramienta;
                                // no se deben seleccionar entidades ni activar el gizmo.
                                let is_placement_tool =
                                    crate::engine3d::config_compat::is_editor_placement_tool(
                                        &state.active_tool,
                                    );

                                if is_placement_tool && pressed {
                                    if let Some(cur) = self.last_cursor {
                                        let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                                        state.ctrl_held = ctrl_active;
                                        // Placement must see the same Shift as the ghost.
                                        state.shift_held = self.shift_held || query_shift_held_os();
                                        match &state.active_tool {
                                            crate::engine3d::config_compat::ActiveTool::QuickBuildPlace {
                                                ..
                                            } => {
                                                state.place_quick_build_at_cursor(Some(cur));
                                            }
                                            crate::engine3d::config_compat::ActiveTool::PlacePlaneTool {
                                                ..
                                            } => {
                                                state.place_plane_tool_at_cursor(Some(cur));
                                            }
                                            crate::engine3d::config_compat::ActiveTool::PlaceParticleEmitter {
                                                ..
                                            } => {
                                                state.place_particle_emitter_at_cursor(Some(cur));
                                            }
                                            crate::engine3d::config_compat::ActiveTool::Terraform {
                                                ..
                                            } => {
                                                state.terraform_press(1);
                                            }
                                            crate::engine3d::config_compat::ActiveTool::ObjectSculpt {
                                                ..
                                            } => state.sculpt_press(false),
                                            crate::engine3d::config_compat::ActiveTool::Cut { .. } => {
                                                state.cut_press();
                                            }
                                            _ => {}
                                        }
                                    }
                                    self.left_click_pos = None;
                                    clear_entity_drag_fields(
                                        &mut self.entity_drag,
                                        &mut self.entity_drag_start,
                                        state,
                                    );
                                } else if (!pressed || !is_placement_tool)
                                    && self.entity_grab.is_none()
                                    && let Some(cur) = self.last_cursor
                                {
                                    try_begin_entity_drag_at_press(
                                        &mut self.entity_drag,
                                        &mut self.entity_drag_start,
                                        &mut self.left_click_pos,
                                        state,
                                        cur,
                                    );
                                }
                            } else {
                                let is_placement_tool_release =
                                    crate::engine3d::config_compat::is_editor_placement_tool(
                                        &state.active_tool,
                                    );
                                if is_placement_tool_release {
                                    // Colocado en press (terraform: fin del trazo).
                                    if matches!(
                                        state.active_tool,
                                        crate::engine3d::config_compat::ActiveTool::Terraform { .. }
                                    ) {
                                        state.terraform_release();
                                    }
                                    state.sculpt_release();
                                } else if self.entity_drag.is_some() {
                                    finish_entity_drag_fields(
                                        &mut self.entity_drag,
                                        &mut self.entity_drag_start,
                                        state,
                                    );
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
                                            let ctrl_active =
                                                self.ctrl_held || query_ctrl_held_os();
                                            state.ctrl_held = ctrl_active;
                                            if !state.handle_tool_click_3d(cur.0, cur.1) {
                                                state.pick_editor_click(cur.0, cur.1);
                                            }
                                        }
                                    }
                                }
                                self.left_click_pos = None;
                            }
                        }
                        MouseButton::Right => {
                            // Clic derecho sobre un elemento HUD en edición:
                            // abre su mini-modal en el editor (evento IPC).
                            // Sin drag/resize ni mirada: la rama de edición
                            // HUD manda sobre el look solo dentro de un elemento.
                            if pressed
                                && state.player_ui_edit_active
                                && !state.is_preview_playing()
                                && self.last_cursor.is_some_and(|cur| {
                                    state.player_ui_right_click_element(cur.0, cur.1)
                                })
                            {
                                self.right_click_pos = None;
                                return false;
                            }
                            // RMB + arrastre = mirar alrededor en el viewport de edición.
                            if pressed {
                                // Solo en edición (en play el RMB es control del juego):
                                // armamos un posible click derecho para abrir propiedades.
                                let arm = !state.is_preview_playing()
                                    && !state.player_ui_edit_active
                                    && self.entity_grab.is_none()
                                    && !state.terraform_is_active()
                                    && !state.sculpt_is_active()
                                    && !state.cut_is_active();
                                if state.terraform_is_active() {
                                    state.terraform_press(-1);
                                }
                                state.sculpt_press(true);
                                self.right_click_pos = if arm { self.last_cursor } else { None };
                                self.right_click_motion = (0.0, 0.0);
                                if arm {
                                    // En Windows, `Confined` con el cursor oculto hace
                                    // que winit recorte el cursor a un rect 1×1 en el
                                    // centro de la ventana, y Windows lo arrastra hasta
                                    // ahí: el cursor salta y el click derecho se pierde.
                                    // `Locked` recorta en la posición actual, sin moverlo.
                                    let window = state.window();
                                    match window.set_cursor_grab(CursorGrabMode::Locked) {
                                        Ok(()) => {
                                            window.set_cursor_visible(false);
                                            self.cursor_captured = true;
                                            self.editor_fly_capture = true;
                                        }
                                        Err(err) => {
                                            // Sin `Locked` no ocultamos el cursor:
                                            // `Confined` + oculto repetiría el salto.
                                            log::warn!(
                                                "[editor] CursorGrabMode::Locked no disponible: {err}; confinando sin ocultar el cursor"
                                            );
                                            window.set_cursor_visible(true);
                                            match window.set_cursor_grab(CursorGrabMode::Confined) {
                                                Ok(()) => {
                                                    self.cursor_captured = true;
                                                    self.editor_fly_capture = true;
                                                }
                                                Err(err) => {
                                                    log::warn!(
                                                        "[editor] no se pudo confinar el cursor: {err}"
                                                    );
                                                    self.cursor_captured = false;
                                                    self.editor_fly_capture = false;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            self.mouse_right = pressed;
                            if !pressed {
                                if self.editor_fly_capture {
                                    let window = state.window();
                                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                                    window.set_cursor_visible(true);
                                    rai_engine_core::platform::release_cursor_clip();
                                    self.clip_rect = None;
                                    self.cursor_captured = false;
                                    self.editor_fly_capture = false;
                                }
                                if !state.is_preview_playing() && self.entity_grab.is_some() {
                                    cancel_entity_grab(&mut self.entity_grab, state);
                                    self.right_click_pos = None;
                                }
                                if state.terraform_is_active() {
                                    state.terraform_release();
                                }
                                state.sculpt_release();
                                // Right click without drag: entity context menu, or
                                // the properties of a particle emitter.
                                if !state.is_preview_playing()
                                    && !state.player_ui_edit_active
                                    && !state.terraform_is_active()
                                    && !state.sculpt_is_active()
                                    && !state.cut_is_active()
                                {
                                    keep_cursor_after_click = self.right_click_pos.is_some();
                                    if let (Some(start), Some(cur)) =
                                        (self.right_click_pos.take(), self.last_cursor)
                                    {
                                        let dx = (cur.0 - start.0).abs();
                                        let dy = (cur.1 - start.1).abs();
                                        if dx < ENTITY_CLICK_DRAG_THRESHOLD_PX
                                            && dy < ENTITY_CLICK_DRAG_THRESHOLD_PX
                                            && !state.open_viewport_context_menu(cur.0, cur.1)
                                            && let Some(id) = state.emitter_at_pixel(cur.0, cur.1)
                                        {
                                            crate::engine3d::ipc::send_event(
                                                &EngineEvent::EmitterPicked { id },
                                            );
                                        }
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
                        && matches!(button, MouseButton::Middle | MouseButton::Right)
                        && !keep_cursor_after_click
                    {
                        // Sin esto, el siguiente arrastre hereda el delta del punto donde se soltó.
                        self.last_cursor = None;
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let cur = (position.x as f32, position.y as f32);
                    if state.player_ui_edit_active
                        && (state.player_ui_text_drag.is_some()
                            || state.player_ui_object_draw_active())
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
                        return false;
                    }
                    if state.ui_menu_open() && state.is_preview_playing() {
                        // Con el menú abierto el movimiento es del HUD egui
                        // (ya alimentado arriba); aquí solo se conserva el
                        // cursor y no se despacha al juego.
                        self.last_cursor = Some(cur);
                        return false;
                    }
                    if self.cursor_captured && state.is_play_controller_active() {
                        self.last_cursor = None;
                        return false;
                    }
                    if state.is_preview_playing() {
                        clear_entity_drag_fields(
                            &mut self.entity_drag,
                            &mut self.entity_drag_start,
                            state,
                        );
                    }
                    if !state.is_preview_playing() {
                        let is_placement_tool =
                            crate::engine3d::config_compat::is_editor_placement_tool(
                                &state.active_tool,
                            );
                        if is_placement_tool {
                            let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                            state.ctrl_held = ctrl_active;
                            state.shift_held = self.shift_held || query_shift_held_os();
                            state.update_tool_overlay_cursor_3d(cur.0, cur.1);
                        }
                    }
                    if let Some((lx, ly)) = self.last_cursor {
                        let dx = cur.0 - lx;
                        let dy = cur.1 - ly;
                        // Si el RMB se movió, fue órbita y no un click derecho.
                        if let Some((sx, sy)) = self.right_click_pos
                            && ((cur.0 - sx).abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX
                                || (cur.1 - sy).abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX)
                        {
                            self.right_click_pos = None;
                        }
                        if let Some(press) = self.left_click_pos {
                            try_promote_left_click_to_entity_drag(
                                &mut self.entity_drag,
                                &mut self.entity_drag_start,
                                &mut self.left_click_pos,
                                state,
                                press,
                                cur,
                            );
                        }
                        if state.is_play_controller_active() {
                            state.apply_fps_mouse_look(dx, dy);
                        }
                        if !state.is_preview_playing() {
                            let shift_active = self.shift_held || query_shift_held_os();
                            self.shift_held = shift_active;
                            state.shift_held = shift_active;
                            let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                            self.ctrl_held = ctrl_active;
                            state.ctrl_held = ctrl_active;

                            if let Some(session) = self.entity_grab.as_ref() {
                                // Shift snaps to the grid, Ctrl is fine movement.
                                state.set_snap_hint_visible(shift_active);
                                state.apply_viewport_grab(
                                    session.plane_point,
                                    session.plane_normal,
                                    &session.start_snapshots,
                                    session.start_world,
                                    cur,
                                    session.constraint_axis,
                                    ctrl_active,
                                    shift_active,
                                );
                            } else {
                                match self.entity_drag {
                                    Some(EntityDragMode::GizmoTranslate(axis)) => {
                                        state.drag_gizmo(
                                            cur.0,
                                            cur.1,
                                            lx,
                                            ly,
                                            axis,
                                            ctrl_active,
                                            shift_active,
                                        );
                                    }
                                    Some(EntityDragMode::GizmoRotate {
                                        axis,
                                        pivot,
                                        start_mouse,
                                        plane_u,
                                        plane_v,
                                    }) => {
                                        if let Some(snapshots) = self.entity_drag_start.as_ref() {
                                            state.drag_gizmo_rotate(
                                                pivot,
                                                snapshots,
                                                start_mouse,
                                                cur,
                                                axis,
                                                plane_u,
                                                plane_v,
                                                ctrl_active,
                                                shift_active,
                                            );
                                        }
                                    }
                                    Some(EntityDragMode::Free {
                                        plane_point,
                                        plane_normal,
                                        ref mut last_world,
                                    }) => {
                                        state.drag_entity_free(
                                            cur.0,
                                            cur.1,
                                            plane_point,
                                            plane_normal,
                                            last_world,
                                            ctrl_active,
                                            shift_active,
                                        );
                                    }
                                    None if self.mouse_right && !self.editor_fly_capture => {
                                        // RMB sin captura: mirar con el cursor libre.
                                        // Capturado, `handle_device_motion` ya aplicó
                                        // el movimiento relativo; no duplicarlo aquí.
                                        state.editor_fly_look(dx, dy);
                                    }
                                    None if self.mouse_middle => {
                                        let nav =
                                        editor_viewport_controls::resolve_editor_camera_nav_mode(
                                            shift_active,
                                            ctrl_active,
                                        );
                                        state.apply_editor_camera_nav(nav, dx, dy);
                                    }
                                    None => {}
                                }
                            }
                        }
                    }
                    // Hover: solo cuando no se está arrastrando ni navegando cámara
                    if !state.is_preview_playing()
                        && !state.player_ui_edit_active
                        && !self.mouse_middle
                        && !self.mouse_right
                        && self.entity_drag.is_none()
                        && self.entity_grab.is_none()
                    {
                        let is_placement_tool =
                            crate::engine3d::config_compat::is_editor_placement_tool(
                                &state.active_tool,
                            );
                        let is_plane_preview = crate::engine3d::config_compat::is_plane_tool_active(
                            &state.active_tool,
                        );
                        if !is_placement_tool && !is_plane_preview {
                            state.update_hover(cur.0, cur.1);
                        }
                    }
                    self.last_cursor = Some(cur);
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    let KeyEvent {
                        physical_key,
                        state: key_state,
                        repeat,
                        text,
                        ..
                    } = event;
                    let pressed = key_state == ElementState::Pressed;

                    let plane_tool_active = matches!(
                        state.active_tool,
                        crate::engine3d::config_compat::ActiveTool::PlacePlaneTool { .. }
                    );

                    if plane_tool_active
                        && plane_tool_rotate_dbg::is_rotate_related_winit_key(
                            physical_key,
                            text.as_deref(),
                        )
                    {
                        plane_tool_rotate_dbg::log_winit_key(
                            physical_key,
                            text.as_deref(),
                            pressed,
                            repeat,
                        );
                    }

                    if plane_tool_active && is_plane_tool_rotate_key(physical_key, text.as_deref())
                    {
                        return false;
                    }

                    // Box shape placement: Q/E rotate 15 degrees on selected axis.
                    if state.pending_box_shape.is_some()
                        && matches!(
                            state.active_tool,
                            crate::engine3d::config_compat::ActiveTool::QuickBuildPlace { .. }
                        )
                        && let Some(q) = qe_rotate_key(physical_key, text.as_deref())
                    {
                        // Held keys: the tick turns the ghost until the keyup.
                        if pressed {
                            state.box_shape_rotate_held.press(q, repeat);
                        } else {
                            state.box_shape_rotate_held.release(q);
                        }
                        return false;
                    }

                    // Terraform brush rotation: Q/E are held-state keys
                    // (keydown starts, keyup stops; the tick integrates
                    // the turn). Both edges are consumed here so the
                    // keys never reach game controls or UI text input.
                    if state.terraform_is_active()
                        && let Some(q) = qe_rotate_key(physical_key, text.as_deref())
                    {
                        if pressed {
                            state.terraform_press_rotate(q, repeat);
                        } else {
                            state.terraform_release_rotate(q);
                        }
                        return false;
                    }

                    // Sculpt brush: held Q/E change the strength.
                    if state.sculpt_is_active()
                        && let Some(q) = qe_rotate_key(physical_key, text.as_deref())
                    {
                        state.sculpt_key(q, pressed, repeat);
                        return false;
                    }

                    let Some(code) = key_code_from_physical(physical_key) else {
                        return false;
                    };

                    // Estado de teclado para el vuelo del viewport de edición. Se registra antes de
                    // los `return` de abajo porque esos consumen el evento, no la tecla.
                    if pressed {
                        self.editor_keys.insert(code);
                    } else {
                        self.editor_keys.remove(&code);
                    }

                    if state.is_preview_playing() && !state.player_ui_edit_active {
                        // Un TextEdit egui enfocado captura el teclado (el
                        // evento ya fue alimentado al ctx egui arriba, y el
                        // propio TextEdit teclea/selecciona/pega ahí): ni
                        // el menú ni el juego ven la tecla (ESC/Enter sueltan
                        // el foco en egui sin cerrar el menú).
                        if state.ui_menu_text_input_focused() {
                            return false;
                        }
                        if let Some(key) = map_keyboard_control_key(code) {
                            if play_menu_key(state, &key, pressed, repeat) {
                                return false;
                            }
                        } else if state.ui_menu_open() {
                            return false;
                        }
                    }
                    if state.player_ui_edit_key_input(code, pressed, repeat) {
                        return false;
                    }
                    if state.player_ui_text_key_input(
                        code,
                        pressed,
                        repeat,
                        text.as_ref().map(|s| s.as_str()),
                    ) {
                        return false;
                    }
                    if state.is_preview_playing() {
                        if let Some(control_key) = map_keyboard_control_key(code)
                            .and_then(|key| state.remap_play_key(&key))
                        {
                            play_game_key(
                                state,
                                &mut self.keyboard_mouse_pressed,
                                &control_key,
                                pressed,
                                repeat,
                            );
                        }
                    } else if pressed
                        && !repeat
                        && code == KeyCode::Space
                        && state.is_play_controller_active()
                        && !state.uses_scripted_play_controller()
                    {
                        state.queue_play_controller_jump();
                    }
                    match code {
                        KeyCode::ControlLeft | KeyCode::ControlRight => {
                            self.ctrl_held = pressed;
                            state.ctrl_held = pressed;
                        }
                        KeyCode::ShiftLeft | KeyCode::ShiftRight => {
                            self.shift_held = pressed;
                            state.shift_held = pressed;
                            // Grid snap toggles at once, without a mouse move.
                            state.refresh_tool_ghost();
                            if !pressed && state.player_ui_edit_active {
                                state.player_ui_on_shift_released();
                            }
                        }
                        // While playing Ctrl crouches: no editor shortcut may fire with it.
                        _ if state.is_preview_playing() => {}
                        KeyCode::KeyZ if pressed && !repeat => {
                            let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                            if self.entity_grab.is_some() && !ctrl_active {
                                set_viewport_transform_constraint(&mut self.entity_grab, 2);
                            } else if ctrl_active {
                                // Ctrl+Shift+Z redoes, like Ctrl+Y.
                                let command = if self.shift_held || query_shift_held_os() {
                                    EngineCommandCommon::Redo
                                } else {
                                    EngineCommandCommon::Undo
                                };
                                state.handle_command(EngineCommand::Common(command));
                            }
                        }
                        KeyCode::KeyY if pressed && !repeat => {
                            let ctrl_active = self.ctrl_held || query_ctrl_held_os();
                            if self.entity_grab.is_some() && !ctrl_active {
                                set_viewport_transform_constraint(&mut self.entity_grab, 1);
                            } else if ctrl_active {
                                state.handle_command(EngineCommand::Common(
                                    EngineCommandCommon::Redo,
                                ));
                            }
                        }
                        KeyCode::KeyC
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && (self.ctrl_held || query_ctrl_held_os()) =>
                        {
                            let ids = state.selected_entities.clone();
                            if !ids.is_empty() {
                                state.copy_entities(&ids);
                            }
                        }
                        KeyCode::KeyV
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && (self.ctrl_held || query_ctrl_held_os()) =>
                        {
                            state.paste_entities(self.last_cursor.map(|(x, y)| [x, y]));
                        }
                        KeyCode::KeyF | KeyCode::NumpadDecimal | KeyCode::Period
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && !(self.ctrl_held || query_ctrl_held_os()) =>
                        {
                            state.frame_selected_in_viewport();
                        }
                        KeyCode::KeyG
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && state.pivot_edit_mode.is_none()
                                && !crate::engine3d::config_compat::is_editor_placement_tool(
                                    &state.active_tool,
                                ) =>
                        {
                            if self.entity_grab.is_some() {
                                finish_entity_grab_confirm(&mut self.entity_grab, state);
                            } else {
                                if let Some(cur) = self.last_cursor
                                    && let Some(session) = try_begin_entity_grab(state, cur)
                                {
                                    self.entity_grab = Some(session);
                                }
                            }
                        }
                        KeyCode::KeyR => {
                            if pressed {
                                let can_hold = !repeat
                                    && !state.is_preview_playing()
                                    && state.pivot_edit_mode.is_none()
                                    && !crate::engine3d::config_compat::is_editor_placement_tool(
                                        &state.active_tool,
                                    );
                                if can_hold && !rotation_drag_active(&self.entity_drag) {
                                    cancel_entity_grab(&mut self.entity_grab, state);
                                    clear_entity_drag_fields(
                                        &mut self.entity_drag,
                                        &mut self.entity_drag_start,
                                        state,
                                    );
                                    state.press_transform_gizmo_rotate();
                                }
                            } else {
                                let rotating = rotation_drag_active(&self.entity_drag);
                                state.release_transform_gizmo_rotate(rotating);
                            }
                        }
                        KeyCode::KeyX
                            if pressed
                                && !repeat
                                && self.entity_grab.is_some()
                                && !(self.ctrl_held || query_ctrl_held_os()) =>
                        {
                            set_viewport_transform_constraint(&mut self.entity_grab, 0);
                        }
                        KeyCode::Escape
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && self.entity_grab.is_some() =>
                        {
                            cancel_entity_grab(&mut self.entity_grab, state);
                        }
                        KeyCode::Escape
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && state.terraform_is_active() =>
                        {
                            state.cancel_terraform_tool();
                        }
                        KeyCode::Escape
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && state.sculpt_is_active() =>
                        {
                            state.cancel_sculpt_tool();
                        }
                        KeyCode::Escape
                            if pressed
                                && !repeat
                                && !state.is_preview_playing()
                                && crate::engine3d::config_compat::is_editor_placement_tool(
                                    &state.active_tool,
                                ) =>
                        {
                            state.cancel_active_editor_tool();
                        }
                        _ => {}
                    }
                }
                WindowEvent::Focused(focused) => {
                    state.engine_window_focused = focused;
                    if !focused {
                        self.keyboard_mouse_pressed.clear();
                        self.gamepad_pressed.clear();
                        // Sin foco no llegan los `KeyUp`: si no se limpian, WASD se queda "pegado"
                        // y la cámara del editor sigue volando aunque se suelten las teclas.
                        self.editor_keys.clear();
                        self.mouse_right = false;
                        self.mouse_middle = false;
                        // Sin foco no llega el soltar: sin esto el flash
                        // `pressed` de teclado quedaría colgado.
                        state.clear_ui_menu_pressed();
                        state.clear_plane_tool_rotate_held();
                        state.box_shape_rotate_held.clear();
                        state.terraform_release();
                        state.terraform_clear_rotate_held();
                        state.sculpt_release();
                        state.sculpt_clear_keys();
                        clear_entity_drag_fields(
                            &mut self.entity_drag,
                            &mut self.entity_drag_start,
                            state,
                        );
                        state.reset_transform_gizmo_hold();
                        if self.cursor_captured {
                            release_cursor_on_focus_loss = true;
                        }
                    } else if state.is_play_controller_active() {
                        recapture_cursor_on_focus_gain = true;
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    if state.is_preview_playing() {
                        return false;
                    }
                    let scroll = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.05,
                    };
                    if state.sculpt_is_active() {
                        state.sculpt_wheel(scroll);
                    } else if state.terraform_is_active() {
                        state.terraform_wheel(scroll);
                    } else if state.uses_editor_viewport_camera() {
                        state.zoom_editor_viewport(scroll);
                    } else {
                        state.camera.zoom(scroll);
                    }
                }
                _ => {}
            }
        }

        if release_cursor_on_focus_loss {
            if let Some(state) = self.state.take() {
                self.release_cursor_after_preview(&state);
                self.state = Some(state);
            }
        } else if recapture_cursor_on_focus_gain && let Some(state) = self.state.take() {
            self.capture_cursor_for_preview(&state);
            self.state = Some(state);
        }
        false
    }
}
