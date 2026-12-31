//! Mouse-move handling outside the main window event match: relative play/editor
//! look and the coalesced CursorMoved branch (records intent, never raycasts).

use super::app_state::App;
use super::drag::{
    ENTITY_CLICK_DRAG_THRESHOLD_PX, EntityDragMode, clear_entity_drag_fields,
    try_promote_left_click_to_entity_drag,
};
use crate::engine3d::config_3d::editor_viewport_controls;
use rai_engine_core::platform::{query_ctrl_held_os, query_shift_held_os};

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
}

/// CursorMoved in viewport coordinates. Position, drags, camera look and
/// placement actions stay immediate; hover and tool previews only record the
/// latest cursor so the frame resolves them at most once.
pub(super) fn cursor_moved(app: &mut App, cur: (f32, f32)) {
    let Some(state) = app.state.as_mut() else {
        return;
    };
    if state.player_ui_edit_active
        && (state.player_ui_text_drag.is_some() || state.player_ui_object_draw_active())
    {
        let shift_active = app.shift_held || query_shift_held_os();
        app.shift_held = shift_active;
        state.shift_held = shift_active;
        // Authoritative, not sticky: `self.ctrl_held || OS`
        // written back here could never clear if a Ctrl keyup
        // was lost (modal/text-field focus), snapping every drag.
        let ctrl_active =
            rai_engine_core::platform::ctrl_snap_active(query_ctrl_held_os(), app.ctrl_held);
        app.ctrl_held = ctrl_active;
        state.ctrl_held = ctrl_active;
        state.player_ui_mouse_move(cur.0, cur.1);
        app.last_cursor = Some(cur);
        return;
    }
    if state.ui_menu_open() && state.is_preview_playing() {
        // Con el menú abierto el movimiento es del HUD egui
        // (ya alimentado arriba); aquí solo se conserva el
        // cursor y no se despacha al juego.
        app.last_cursor = Some(cur);
        return;
    }
    if app.cursor_captured && state.is_play_controller_active() {
        app.last_cursor = None;
        return;
    }
    if state.is_preview_playing() {
        clear_entity_drag_fields(&mut app.entity_drag, &mut app.entity_drag_start, state);
    }
    if !state.is_preview_playing() {
        let is_placement_tool =
            crate::engine3d::config_compat::is_editor_placement_tool(&state.active_tool);
        if is_placement_tool {
            let ctrl_active = app.ctrl_held || query_ctrl_held_os();
            state.ctrl_held = ctrl_active;
            state.shift_held = app.shift_held || query_shift_held_os();
            state.record_tool_cursor(cur);
        }
    }
    if let Some((lx, ly)) = app.last_cursor {
        let dx = cur.0 - lx;
        let dy = cur.1 - ly;
        // Si el RMB se movió, fue órbita y no un click derecho.
        if let Some((sx, sy)) = app.right_click_pos
            && ((cur.0 - sx).abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX
                || (cur.1 - sy).abs() >= ENTITY_CLICK_DRAG_THRESHOLD_PX)
        {
            app.right_click_pos = None;
        }
        if let Some(press) = app.left_click_pos {
            try_promote_left_click_to_entity_drag(
                &mut app.entity_drag,
                &mut app.entity_drag_start,
                &mut app.left_click_pos,
                state,
                press,
                cur,
            );
        }
        if state.is_play_controller_active() {
            state.apply_fps_mouse_look(dx, dy);
        }
        if !state.is_preview_playing() {
            let shift_active = app.shift_held || query_shift_held_os();
            app.shift_held = shift_active;
            state.shift_held = shift_active;
            let ctrl_active = app.ctrl_held || query_ctrl_held_os();
            app.ctrl_held = ctrl_active;
            state.ctrl_held = ctrl_active;

            if let Some(session) = app.entity_grab.as_ref() {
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
                match app.entity_drag {
                    Some(EntityDragMode::GizmoTranslate(axis)) => {
                        state.drag_gizmo(cur.0, cur.1, lx, ly, axis, ctrl_active, shift_active);
                    }
                    Some(EntityDragMode::GizmoRotate {
                        axis,
                        pivot,
                        start_mouse,
                        plane_u,
                        plane_v,
                    }) => {
                        if let Some(snapshots) = app.entity_drag_start.as_ref() {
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
                    None if app.mouse_right && !app.editor_fly_capture => {
                        // RMB sin captura: mirar con el cursor libre.
                        // Capturado, `handle_device_motion` ya aplicó
                        // el movimiento relativo; no duplicarlo aquí.
                        state.editor_fly_look(dx, dy);
                    }
                    None if app.mouse_middle => {
                        let nav = editor_viewport_controls::resolve_editor_camera_nav_mode(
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
    // Hover: solo se registra; el frame decide una única vez (y lo suspende
    // mientras se vuela o mira con la cámara).
    if !state.is_preview_playing()
        && !state.player_ui_edit_active
        && app.entity_drag.is_none()
        && app.entity_grab.is_none()
    {
        let is_placement_tool =
            crate::engine3d::config_compat::is_editor_placement_tool(&state.active_tool);
        let is_plane_preview =
            crate::engine3d::config_compat::is_plane_tool_active(&state.active_tool);
        if !is_placement_tool && !is_plane_preview {
            state.record_hover_cursor(cur);
        }
    }
    app.last_cursor = Some(cur);
}
