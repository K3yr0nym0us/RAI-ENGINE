use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};

use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent};
use rai_engine_core::platform::query_shift_held_os;
use rai_engine_core::surface::SurfacePresentError;

use super::input::{
    ENTITY_CLICK_DRAG_THRESHOLD_PX, map_gamepad_control_key, map_keyboard_control_key,
    map_mouse_control_key, query_ctrl_held_os,
};

impl super::App {
    /// Cuerpo común del event loop standalone y del host del editor.
    pub(super) fn handle_event(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        event: WindowEvent,
    ) {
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
