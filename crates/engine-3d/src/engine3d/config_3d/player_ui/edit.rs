//! Vista de edición de UI del jugador (3D): cámara FPS del panel Cámara sin modo play.

use glam::Vec3;

use crate::engine3d::config_compat::ActiveTool;
use crate::engine3d::engine::State;
use crate::engine3d::gizmo::{GizmoBuffer, GizmoVertex};
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::vulkan::SharedGpu;

pub use rai_engine_core::player_ui::grid::{player_ui_grid_steps, snap_ndc_point_to_grid};

/// Snapshot del viewport de editor al entrar en edición UI.
#[derive(Clone, Copy, Debug)]
pub struct PlayerUiEditViewportRestore {
    editor_viewport_yaw: f32,
    editor_viewport_pitch: f32,
    editor_viewport_distance: f32,
    editor_orbit_target: Vec3,
    play_camera_eye_position: Vec3,
    /// Pies del jugador al entrar: el ojo se restaura como offset sobre los
    /// pies actuales, nunca como posición absoluta (la instalación diferida
    /// del modelo puede mover los pies mientras dura la edición y dejar el
    /// ojo absoluto a media altura del cuerpo).
    play_character_feet: Vec3,
    camera_yaw: f32,
    camera_pitch: f32,
}

/// Ojo restaurado al salir de la edición UI: mismo offset ojo−pies que al
/// entrar, aplicado sobre los pies actuales.
fn restored_eye_from_snapshot(feet_now: Vec3, snapshot_eye: Vec3, snapshot_feet: Vec3) -> Vec3 {
    feet_now + (snapshot_eye - snapshot_feet)
}

impl State {
    /// Vista desde el ojo del jugador (play real o edición UI), sin órbita de editor.
    pub fn uses_player_fps_viewport(&self) -> bool {
        self.has_play_character()
            && (self.is_play_controller_active() || self.player_ui_edit_active)
    }

    pub fn rebuild_player_ui_screen_grid(&mut self) {
        self.ui_work_grid_buffer = if self.player_ui_edit_active {
            let vw = self.size.width.max(1) as f32;
            let vh = self.size.height.max(1) as f32;
            build_player_ui_screen_grid(&self.vulkan, vw, vh)
        } else {
            crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[])
        };
    }

    pub fn apply_player_ui_edit_mode(
        &mut self,
        active: bool,
        scope: Option<&str>,
        screen_id: Option<&str>,
    ) {
        if active {
            if self.player_ui_edit_active {
                self.set_player_ui_edit_context(
                    scope.map(str::to_string),
                    screen_id.map(str::to_string),
                );
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                return;
            }
        } else if !self.player_ui_edit_active {
            return;
        }

        if active {
            self.player_ui_edit_restore = Some(PlayerUiEditViewportRestore {
                editor_viewport_yaw: self.editor_viewport_yaw,
                editor_viewport_pitch: self.editor_viewport_pitch,
                editor_viewport_distance: self.editor_viewport_distance,
                editor_orbit_target: self.editor_orbit_target,
                play_camera_eye_position: self.play_camera_eye_position,
                play_character_feet: self.play_character_feet_position(),
                camera_yaw: self.camera.yaw,
                camera_pitch: self.camera.pitch,
            });

            self.player_ui_edit_active = true;
            self.suspend_world_picking_for_ui_edit();
            self.active_tool = ActiveTool::None;
            self.tool_overlay_buffer =
                crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
            self.set_player_ui_edit_context(
                scope.map(str::to_string),
                screen_id.map(str::to_string),
            );
            self.rebuild_player_ui_overlay();
            self.rebuild_player_ui_screen_grid();
            self.emit_player_ui_text_boxes_list();
        } else {
            self.player_ui_edit_active = false;
            self.cancel_player_ui_object_draw();
            self.clear_player_ui_text_interaction();
            self.set_player_ui_edit_context(None, None);
            self.rebuild_player_ui_overlay();
            if let Some(restore) = self.player_ui_edit_restore.take() {
                self.editor_viewport_yaw = restore.editor_viewport_yaw;
                self.editor_viewport_pitch = restore.editor_viewport_pitch;
                self.editor_viewport_distance = restore.editor_viewport_distance;
                self.editor_orbit_target = restore.editor_orbit_target;
                self.play_camera_eye_position = restored_eye_from_snapshot(
                    self.play_character_feet_position(),
                    restore.play_camera_eye_position,
                    restore.play_character_feet,
                );
                if self.has_play_character() {
                    self.capture_play_camera_follow_offset();
                }
                self.camera.yaw = restore.camera_yaw;
                self.camera.pitch = restore.camera_pitch;
                self.sync_editor_camera_entity_from_viewport();
            }
            self.rebuild_player_ui_screen_grid();
            log::info!("[player-ui] vista de edición desactivada");
        }
    }

    /// En edición UI el ratón solo interactúa con el HUD; sin hover/selección del mundo 3D.
    pub fn suspend_world_picking_for_ui_edit(&mut self) {
        if self.hovered_entity.take().is_some() {
            send_event(&EngineEvent::EntityUnhovered);
        }
        self.hovered_gizmo_axis = None;
        self.active_gizmo_axis = None;
        if self.selected_entity.is_some() || !self.selected_entities.is_empty() {
            self.selected_entity = None;
            self.selected_entities.clear();
            send_event(&EngineEvent::EntityDeselected);
        }
    }
}

/// Cuadrícula de trabajo en NDC (regla sobre el viewport del jugador).
fn build_player_ui_screen_grid(gpu: &SharedGpu, viewport_w: f32, viewport_h: f32) -> GizmoBuffer {
    let mut verts: Vec<GizmoVertex> = Vec::new();

    let extent = 1.0_f32;
    // Authored-space grid (reference steps), Y-scaled to render below so
    // the lines align with authored snap positions at any aspect.
    let (step_x, step_y) = player_ui_grid_steps(
        super::config::HUD_REFERENCE_WIDTH_PX,
        super::config::HUD_REFERENCE_HEIGHT_PX,
    );
    let z = 0.0_f32;

    let gc = [0.42_f32, 0.42, 0.52, 0.38];
    let bc = [0.88_f32, 0.88, 0.92, 0.55];
    let xc = [0.82_f32, 0.32, 0.32, 0.50];
    let yc = [0.32_f32, 0.78, 0.38, 0.50];

    let corners = [
        [-extent, extent, z],
        [extent, extent, z],
        [extent, -extent, z],
        [-extent, -extent, z],
    ];
    for i in 0..4_usize {
        push_line(&mut verts, corners[i], corners[(i + 1) % 4], bc);
    }
    push_line(&mut verts, [-extent, 0.0, z], [extent, 0.0, z], xc);
    push_line(&mut verts, [0.0, -extent, z], [0.0, extent, z], yc);

    let mut x = -extent;
    while x <= extent + 1e-4 {
        if x.abs() > step_x * 0.45 {
            push_line(&mut verts, [x, -extent, z], [x, extent, z], gc);
        }
        x += step_x;
    }
    let mut y = -extent;
    while y <= extent + 1e-4 {
        if y.abs() > step_y * 0.45 {
            push_line(&mut verts, [-extent, y, z], [extent, y, z], gc);
        }
        y += step_y;
    }

    let (fx, fy) = super::config::hud_layout_factors(viewport_w, viewport_h);
    for vert in &mut verts {
        vert.position[0] *= fx;
        vert.position[1] *= fy;
    }
    crate::engine3d::gizmo::build_lines_from_vertices(gpu, &verts)
}

fn push_line(verts: &mut Vec<GizmoVertex>, a: [f32; 3], b: [f32; 3], color: [f32; 4]) {
    verts.push(GizmoVertex { position: a, color });
    verts.push(GizmoVertex { position: b, color });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regresión: al entrar en edición UI con la instalación diferida del
    /// modelo aún pendiente, pies/ojo valen (-0.85 / 0.75). Al salir, la
    /// instalación ya movió los pies a 0 y el ojo a 1.6: restaurar el ojo
    /// absoluto del snapshot lo dejaba en 0.75 (pelvis) en el siguiente play.
    #[test]
    fn eye_restore_follows_feet_moved_by_deferred_install() {
        let restored = restored_eye_from_snapshot(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.75, 0.0),
            Vec3::new(0.0, -0.85, 0.0),
        );
        assert!(
            (restored - Vec3::new(0.0, 1.6, 0.0)).length() < 1e-6,
            "ojo restaurado = {restored}"
        );
    }

    #[test]
    fn eye_restore_keeps_absolute_eye_when_feet_unmoved() {
        let restored = restored_eye_from_snapshot(
            Vec3::new(1.0, 0.0, 2.0),
            Vec3::new(1.0, 1.6, 2.0),
            Vec3::new(1.0, 0.0, 2.0),
        );
        assert!((restored - Vec3::new(1.0, 1.6, 2.0)).length() < 1e-6);
    }

    #[test]
    fn eye_restore_follows_xz_feet_motion() {
        let restored = restored_eye_from_snapshot(
            Vec3::new(3.0, 0.0, -1.0),
            Vec3::new(1.0, 1.6, 2.0),
            Vec3::new(1.0, 0.0, 2.0),
        );
        assert!((restored - Vec3::new(3.0, 1.6, -1.0)).length() < 1e-6);
    }
}
