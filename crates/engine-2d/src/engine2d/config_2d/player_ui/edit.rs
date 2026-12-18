//! Vista de edición de UI del jugador (2D): cuadrícula NDC sobre el viewport.

use crate::engine2d::config_2d::ActiveTool;
use crate::engine2d::engine::State;
use crate::engine2d::gizmo::{self, GizmoBuffer, GizmoVertex};
use crate::engine2d::ipc::{EngineEvent, send_event};

pub use rai_engine_core::player_ui::grid::{player_ui_grid_steps, snap_ndc_point_to_grid};

impl State {
    pub fn rebuild_player_ui_screen_grid(&mut self) {
        self.ui_work_grid_buffer = if self.player_ui_edit_active {
            let vw = self.size.width.max(1) as f32;
            let vh = self.size.height.max(1) as f32;
            build_player_ui_screen_grid(vw, vh)
        } else {
            gizmo::build_from_vertices(&[])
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
                self.player_ui_edit_preview = None;
                self.set_player_ui_edit_context(
                    scope.map(str::to_string),
                    screen_id.map(str::to_string),
                );
                self.emit_player_ui_text_boxes_list();
                return;
            }
        } else if !self.player_ui_edit_active {
            return;
        }

        if active {
            self.player_ui_edit_active = true;
            self.player_ui_edit_preview = None;
            self.suspend_world_picking_for_ui_edit();
            self.active_tool = ActiveTool::None;
            self.tool_overlay_buffer = gizmo::build_from_vertices(&[]);
            self.set_player_ui_edit_context(
                scope.map(str::to_string),
                screen_id.map(str::to_string),
            );
            self.rebuild_player_ui_screen_grid();
            self.emit_player_ui_text_boxes_list();
        } else {
            self.player_ui_edit_active = false;
            self.player_ui_edit_preview = None;
            self.cancel_player_ui_object_draw();
            self.clear_player_ui_text_interaction();
            self.set_player_ui_edit_context(None, None);
            self.rebuild_player_ui_screen_grid();
            log::info!("[player-ui] vista de edición desactivada");
        }
    }

    /// En edición UI el ratón solo interactúa con el HUD; sin hover/selección del mundo 2D.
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

/// Line positions of the editing grid in *effective* viewport NDC:
/// effective steps are the authored snap steps scaled by the layout
/// factors, and lines sit at multiples of the effective step from the
/// centre covering `[-1, 1]` on both axes. A line therefore coincides
/// exactly with the transformed authored snap position it belongs to,
/// while the grid always reaches the viewport edges (unlike scaling an
/// authored `[-1, 1]` grid, which insets it by the letterbox factors).
fn grid_line_positions(viewport_w: f32, viewport_h: f32) -> (Vec<f32>, Vec<f32>) {
    let (step_x_auth, step_y_auth) = rai_engine_core::player_ui::grid::player_ui_grid_steps(
        rai_engine_core::player_ui::config::HUD_REFERENCE_WIDTH_PX,
        rai_engine_core::player_ui::config::HUD_REFERENCE_HEIGHT_PX,
    );
    let (fx, fy) = rai_engine_core::player_ui::hud_layout_factors(viewport_w, viewport_h);
    let axis = |step_eff: f32| {
        let max_k = (1.0 / step_eff.max(1e-6)).floor() as i32;
        (-max_k..=max_k).map(|k| k as f32 * step_eff).collect()
    };
    (axis(step_x_auth * fx), axis(step_y_auth * fy))
}

/// Cuadrícula de trabajo en NDC (regla sobre el viewport).
fn build_player_ui_screen_grid(viewport_w: f32, viewport_h: f32) -> GizmoBuffer {
    let mut verts: Vec<GizmoVertex> = Vec::new();

    let extent = 1.0_f32;
    let (step_x_auth, step_y_auth) = rai_engine_core::player_ui::grid::player_ui_grid_steps(
        rai_engine_core::player_ui::config::HUD_REFERENCE_WIDTH_PX,
        rai_engine_core::player_ui::config::HUD_REFERENCE_HEIGHT_PX,
    );
    let (fx, fy) = rai_engine_core::player_ui::hud_layout_factors(viewport_w, viewport_h);
    let step_x = step_x_auth * fx;
    let step_y = step_y_auth * fy;
    let (xs, ys) = grid_line_positions(viewport_w, viewport_h);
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

    for x in xs {
        if x.abs() > step_x * 0.45 {
            push_line(&mut verts, [x, -extent, z], [x, extent, z], gc);
        }
    }
    for y in ys {
        if y.abs() > step_y * 0.45 {
            push_line(&mut verts, [-extent, y, z], [extent, y, z], gc);
        }
    }

    gizmo::build_from_vertices(&verts)
}

fn push_line(verts: &mut Vec<GizmoVertex>, a: [f32; 3], b: [f32; 3], color: [f32; 4]) {
    verts.push(GizmoVertex { position: a, color });
    verts.push(GizmoVertex { position: b, color });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_lines_cover_viewport_and_match_transformed_snap_at_any_aspect() {
        let (step_x_auth, step_y_auth) = player_ui_grid_steps(
            rai_engine_core::player_ui::config::HUD_REFERENCE_WIDTH_PX,
            rai_engine_core::player_ui::config::HUD_REFERENCE_HEIGHT_PX,
        );
        let (ref_xs, ref_ys) = grid_line_positions(1920.0, 1080.0);
        for (vw, vh) in [
            (1920.0_f32, 1080.0_f32),
            (2560.0, 1080.0),
            (1890.0, 888.0),
            (800.0, 1000.0),
        ] {
            let (fx, fy) = rai_engine_core::player_ui::hud_layout_factors(vw, vh);
            let (step_x, step_y) = (step_x_auth * fx, step_y_auth * fy);
            let (xs, ys) = grid_line_positions(vw, vh);
            // (a) Coverage: first/last lines within one step of each edge.
            assert!(
                xs[0] >= -1.0 && xs[0] <= -1.0 + step_x + 1e-6,
                "{vw}x{vh}: primera vertical {} lejos del borde",
                xs[0]
            );
            assert!(
                *xs.last().unwrap() >= 1.0 - step_x - 1e-6 && *xs.last().unwrap() <= 1.0,
                "{vw}x{vh}: última vertical lejos del borde"
            );
            assert!(ys[0] >= -1.0 && ys[0] <= -1.0 + step_y + 1e-6);
            assert!(*ys.last().unwrap() >= 1.0 - step_y - 1e-6 && *ys.last().unwrap() <= 1.0);
            // (b) Every line is a multiple of the effective step and maps
            // back to an authored snap multiple.
            for x in &xs {
                let k = x / step_x;
                assert!((k - k.round()).abs() < 1e-4, "{vw}x{vh}: x={x} no múltiplo");
                let authored_k = (x / fx) / step_x_auth;
                assert!(
                    (authored_k - authored_k.round()).abs() < 1e-4,
                    "{vw}x{vh}: x={x} sin correspondencia de snap"
                );
            }
            for y in &ys {
                let k = y / step_y;
                assert!((k - k.round()).abs() < 1e-4, "{vw}x{vh}: y={y} no múltiplo");
            }
            // (c) Density follows the effective step: on the axis whose
            // factor is 1 the count matches the reference exactly.
            if fy == 1.0 {
                assert_eq!(ys.len(), ref_ys.len(), "{vw}x{vh}: conteo horizontal");
            }
            if fx == 1.0 {
                assert_eq!(xs.len(), ref_xs.len(), "{vw}x{vh}: conteo vertical");
            }
            assert!(
                xs.len() <= ref_xs.len() * 3 / 2 + 2,
                "{vw}x{vh}: demasiadas verticales"
            );
        }
    }
}
