use super::entity_markers::{ActiveTool, CharacterMarker, ScenarioMarker};
use super::overlay::build_tool_overlay;
use super::world_xy::{screen_pixel_to_world_xy, transform_visual_center};
use crate::engine2d::ecs::Transform;
use crate::engine2d::engine::State;
use crate::engine2d::gizmo;
use crate::engine2d::ipc::{EngineEvent, send_event};
use glam::Vec3 as GlamVec3;

impl State {
    pub fn screen_to_world_2d(&self, pixel_x: f32, pixel_y: f32) -> Option<(f32, f32)> {
        let cam = self.camera_2d.as_ref()?;
        let w = self.size.width as f32;
        let h = self.size.height as f32;
        Some(screen_pixel_to_world_xy(cam, w, h, pixel_x, pixel_y))
    }

    /// Centro visual XY de la entidad (`Transform` + `visual_offsets` si existe).
    pub fn entity_visual_center(&self, entity: crate::engine2d::ecs::EntityId) -> Option<GlamVec3> {
        let t = self.world.get::<crate::engine2d::ecs::Transform>(entity)?;
        Some(transform_visual_center(
            t.position,
            self.visual_offsets.get(&entity).copied(),
        ))
    }

    fn snap_size_to_grid_2d(&self, size: f32) -> f32 {
        let cell = self.grid_config.cell_size.max(0.05);
        let sign = if size < 0.0 { -1.0 } else { 1.0 };
        let snapped_cells = (size.abs() / cell).round().max(1.0);
        sign * snapped_cells * cell
    }

    pub(super) fn quick_build_effective_scale_2d(&self) -> Option<[f32; 3]> {
        let base_scale = self.quick_build_preview_scale?;
        let preview_kind = self.quick_build_preview_kind.as_deref()?;

        if self.shift_held && preview_kind == "scenario" {
            Some([
                self.snap_size_to_grid_2d(base_scale[0]),
                self.snap_size_to_grid_2d(base_scale[1]),
                base_scale[2],
            ])
        } else {
            Some(base_scale)
        }
    }

    pub(super) fn quick_build_snap_position_2d(&self, wx: f32, wy: f32) -> Option<(f32, f32)> {
        if !self.shift_held {
            return None;
        }
        let ghost_id = self.quick_build_ghost_id?;
        let preview_path = self.quick_build_preview_path.as_deref()?;
        let preview_kind = self.quick_build_preview_kind.as_deref()?;
        let effective_scale = self.quick_build_effective_scale_2d()?;
        let ghost_half_w = effective_scale[0].abs() * 0.5;
        let ghost_half_h = effective_scale[1].abs() * 0.5;

        let candidates = if preview_kind == "scenario" {
            &self.scenario_entities
        } else {
            &self.character_entities
        };

        let mut best: Option<(f32, (f32, f32))> = None;
        for &id in candidates {
            if id == ghost_id {
                continue;
            }

            let same_blueprint = if preview_kind == "scenario" {
                self.world
                    .get::<ScenarioMarker>(id)
                    .map(|m| m.path.as_str() == preview_path)
                    .unwrap_or(false)
            } else {
                self.world
                    .get::<CharacterMarker>(id)
                    .map(|m| m.path.as_str() == preview_path)
                    .unwrap_or(false)
            };
            if !same_blueprint {
                continue;
            }

            let Some(t) = self.world.get::<Transform>(id) else {
                continue;
            };
            let entity_scale_x = if preview_kind == "scenario" {
                self.snap_size_to_grid_2d(t.scale.x)
            } else {
                t.scale.x
            };
            let entity_scale_y = if preview_kind == "scenario" {
                self.snap_size_to_grid_2d(t.scale.y)
            } else {
                t.scale.y
            };
            let entity_half_w = entity_scale_x.abs() * 0.5;
            let entity_half_h = entity_scale_y.abs() * 0.5;

            let dx = wx - t.position.x;
            let dy = wy - t.position.y;

            let snap_x = t.position.x
                + if dx >= 0.0 {
                    entity_half_w + ghost_half_w
                } else {
                    -(entity_half_w + ghost_half_w)
                };
            let snap_y = t.position.y;

            let snap_x_v = t.position.x;
            let snap_y_v = t.position.y
                + if dy >= 0.0 {
                    entity_half_h + ghost_half_h
                } else {
                    -(entity_half_h + ghost_half_h)
                };

            let dist_h = ((wx - snap_x).powi(2) + (wy - snap_y).powi(2)).sqrt();
            let dist_v = ((wx - snap_x_v).powi(2) + (wy - snap_y_v).powi(2)).sqrt();

            let (dist, candidate) = if dist_h <= dist_v {
                (dist_h, (snap_x, snap_y))
            } else {
                (dist_v, (snap_x_v, snap_y_v))
            };

            let threshold = (entity_half_w + ghost_half_w)
                .max(entity_half_h + ghost_half_h)
                .max(0.25)
                * 1.35;
            if dist > threshold {
                continue;
            }

            if best.is_none_or(|(best_dist, _)| dist < best_dist) {
                best = Some((dist, candidate));
            }
        }

        if let Some((_, p)) = best {
            return Some(p);
        }

        let cell = self.grid_config.cell_size.max(0.05);
        let gx = (wx / cell).floor() * cell + cell * 0.5;
        let gy = (wy / cell).floor() * cell + cell * 0.5;
        Some((gx, gy))
    }

    pub fn update_tool_overlay_cursor_2d(&mut self, pixel_x: f32, pixel_y: f32) {
        let Some((wx, wy)) = self.screen_to_world_2d(pixel_x, pixel_y) else {
            return;
        };
        let quick_build_snap_target = self.quick_build_snap_position_2d(wx, wy);
        match &mut self.active_tool {
            ActiveTool::DrawCollider {
                points_world,
                cursor_world,
            }
            | ActiveTool::DrawExecutionArea {
                points_world,
                cursor_world,
            } => {
                *cursor_world = Some([wx, wy]);
                let pts_clone = points_world.clone();
                self.tool_overlay_buffer = build_tool_overlay(&pts_clone, *cursor_world);
            }
            ActiveTool::QuickBuildPlace { cursor_world } => {
                let (target_x, target_y) = quick_build_snap_target.unwrap_or((wx, wy));
                *cursor_world = Some([target_x, target_y]);
                let effective_scale = self.quick_build_effective_scale_2d();
                if let Some(ghost_id) = self.quick_build_ghost_id
                    && let Some(t) = self.world.get_mut::<Transform>(ghost_id)
                {
                    if let Some(scale) = effective_scale {
                        t.scale = GlamVec3::new(scale[0], scale[1], scale[2]);
                    }
                    t.position = GlamVec3::new(target_x, target_y, 0.5);
                }
                self.tool_overlay_buffer = gizmo::build_from_vertices(&[]);
                send_event(&EngineEvent::QuickBuildMove {
                    x: target_x,
                    y: target_y,
                });
            }
            ActiveTool::None => {}
        }
    }

    pub fn undo_last_tool_step_2d(&mut self) -> bool {
        match &mut self.active_tool {
            ActiveTool::DrawCollider {
                points_world,
                cursor_world,
            }
            | ActiveTool::DrawExecutionArea {
                points_world,
                cursor_world,
            } => {
                if points_world.pop().is_some() {
                    let pts_clone = points_world.clone();
                    self.tool_overlay_buffer = build_tool_overlay(&pts_clone, *cursor_world);
                    send_event(&EngineEvent::DrawingProgress {
                        count: points_world.len() as u32,
                    });
                    return true;
                }
                false
            }
            ActiveTool::None => false,
            // QuickBuildPlace no tiene pasos que deshacer aquí; Ctrl+Z en JS deshace la entidad colocada
            ActiveTool::QuickBuildPlace { .. } => false,
        }
    }
}
