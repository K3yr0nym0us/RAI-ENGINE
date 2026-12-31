//! Sculpt tool in the engine: brush lifecycle, strokes, undo and commands.

use glam::{Quat, Vec3};
use rai_engine_core::sculpt::{
    SCULPT_MAX_REPEAT, SCULPT_MAX_STROKES, SCULPT_STRENGTH_SPEED_PER_S, SculptDetail, SculptMode,
    SculptStroke, sculpt_radius, sculpt_unit,
};
use rai_engine_core::terraform::TerraformRotateHeld;

use super::geometry::{Dab, Limits, apply_dab, mirrored, raycast, triangle_count, vertex_count};
use super::{SculptState, figure_mesh, original_state};
use crate::engine3d::config_3d::placement_ghost::shape_local_bounds;
use crate::engine3d::config_compat::ActiveTool;
use crate::engine3d::ecs::{EntityId, MeshComponent, MeshLocalAabb, StaticModelParts, Transform};
use crate::engine3d::engine::{State, UndoAction};
use crate::engine3d::gizmo::{GizmoVertex, write_triangles};
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::merge::SharedMergedMesh;
use crate::engine3d::merge::data::{MERGED_MARKER, MergedMesh};
use crate::engine3d::merge::spawn::merged_part;
use crate::engine3d::mesh::{BoxShapeKind, Vertex, generate_tangents, upload, upload_mapped};

/// Seconds between dabs while a button is held.
const DAB_INTERVAL: f32 = 1.0 / 30.0;
/// Blend factor per second of the smooth, flatten and pinch brushes at full
/// strength.
const BLEND_PER_S: f32 = 6.0;
/// Radius fraction moved per dab by a command at full strength.
const COMMAND_STEP: f32 = 0.5;
/// Dabs one command may apply, counting repeats and mirrors.
const MAX_COMMAND_DABS: usize = 512;
const PREVIEW_SEGMENTS: usize = 48;
const RING_COLOR: [f32; 4] = [0.25, 0.85, 1.0, 1.0];
const FILL_COLOR: [f32; 4] = [0.25, 0.85, 1.0, 0.22];

/// Brush settings of the active tool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SculptBrush {
    pub mode: SculptMode,
    pub radius: f32,
    pub strength: f32,
    pub falloff: f32,
    pub detail: SculptDetail,
    /// Mirror per local axis of the sculpted entity.
    pub symmetry: [bool; 3],
}

impl SculptBrush {
    pub fn clamped(mut self) -> Self {
        self.radius = sculpt_radius(self.radius);
        self.strength = sculpt_unit(self.strength, 0.5);
        self.falloff = sculpt_unit(self.falloff, 0.75);
        self
    }
}

/// Surface point under the cursor, in world space.
#[derive(Debug, Clone, Copy)]
pub struct SculptCursor {
    pub id: EntityId,
    pub point: Vec3,
    pub normal: Vec3,
}

/// Stroke in progress while a mouse button is held.
pub struct SculptStrokeInProgress {
    id: EntityId,
    invert: bool,
    before: SculptState,
    mesh: MergedMesh,
    elapsed: f32,
    changed: bool,
    capped: bool,
}

fn error(message: impl Into<String>) {
    send_event(&EngineEvent::Error {
        message: message.into(),
    });
}

impl State {
    /// Figures and merged entities; characters and imported models are not.
    pub(crate) fn is_sculptable(&self, id: EntityId) -> bool {
        self.play_character_entity != Some(id)
            && !self.entity_is_npc_for(id)
            && self
                .save_registry
                .meta
                .get(&id)
                .is_some_and(|meta| meta.box_shape.is_some() || meta.merged_mesh.is_some())
    }

    pub(crate) fn sculpt_state(&self, id: EntityId) -> Option<SculptState> {
        let meta = self.save_registry.meta.get(&id)?;
        Some(SculptState {
            box_shape: meta.box_shape.clone(),
            mesh: meta.merged_mesh.clone(),
        })
    }

    fn sculpt_source(&self, id: EntityId) -> Option<MergedMesh> {
        let meta = self.save_registry.meta.get(&id)?;
        if let Some(mesh) = &meta.merged_mesh {
            return Some((**mesh).clone());
        }
        meta.box_shape.as_ref().map(figure_mesh)
    }

    /// Replaces the GPU geometry of `id` in the mesh slots it owns.
    pub(crate) fn upload_sculpt_geometry(&mut self, id: EntityId, mesh: &MergedMesh, mapped: bool) {
        let Some(component) = self.world.get::<MeshComponent>(id).cloned() else {
            return;
        };
        let component_flat = self.figure_tex_uses_flat_color(component.tex_idx);
        let mut parts = self
            .world
            .get::<StaticModelParts>(id)
            .map(|p| p.parts.clone())
            .unwrap_or_else(|| {
                let color = mesh.submeshes.first().map_or([1.0; 4], |sub| sub.color);
                vec![merged_part(
                    component.mesh_idx,
                    component.tex_idx,
                    color,
                    component_flat,
                )]
            });
        for (index, sub) in mesh.submeshes.iter().enumerate() {
            let mut vertices: Vec<Vertex> = sub
                .positions
                .iter()
                .zip(&sub.normals)
                .zip(&sub.uvs)
                .map(|((&position, &normal), &uv)| Vertex {
                    position,
                    normal,
                    uv,
                    tangent: [0.0; 4],
                })
                .collect();
            generate_tangents(&mut vertices, &sub.indices);
            let gpu = if mapped {
                upload_mapped(&self.vulkan, &vertices, &sub.indices, "sculpt")
            } else {
                upload(&self.vulkan, &vertices, &sub.indices, "sculpt", None)
            };
            let tex_idx = self.ensure_box_shape_texture(&crate::engine3d::ipc::BoxShapeSnapshot {
                color: sub.color,
                texture_path: sub.texture_path.clone(),
                ..Default::default()
            });
            let flat = self.figure_tex_uses_flat_color(tex_idx);
            let slot = match parts.get(index).map(|part| part.mesh_idx) {
                Some(slot) if slot < self.meshes.len() => {
                    self.meshes[slot] = gpu;
                    slot
                }
                _ => {
                    let slot = self.meshes.len();
                    self.meshes.push(gpu);
                    slot
                }
            };
            let part = merged_part(slot, tex_idx, sub.color, flat);
            if let Some(existing) = parts.get_mut(index) {
                *existing = part;
            } else {
                parts.push(part);
            }
        }
        parts.truncate(mesh.submeshes.len());
        let (min, max) = mesh.bounds();
        self.world.insert(id, MeshLocalAabb { min, max });
        self.world.insert(id, StaticModelParts { parts });
    }

    fn restore_figure_geometry(&mut self, id: EntityId, state: &SculptState) {
        let Some(shape) = state.box_shape.as_ref() else {
            return;
        };
        let Some(component) = self.world.get::<MeshComponent>(id).cloned() else {
            return;
        };
        let gpu = crate::engine3d::mesh::create_box_shape_mesh(&self.vulkan, shape);
        if let Some(slot) = self.meshes.get_mut(component.mesh_idx) {
            *slot = gpu;
        }
        let tex_idx = self.ensure_box_shape_texture(shape);
        if let Some(mesh) = self.world.get_mut::<MeshComponent>(id) {
            mesh.tex_idx = tex_idx;
        }
        self.world.remove_component::<StaticModelParts>(id);
        self.world.remove_component::<MeshLocalAabb>(id);
    }

    /// Makes `id` show, save and collide as `state`.
    pub(crate) fn apply_sculpt_state(&mut self, id: EntityId, state: &SculptState) {
        let previous = self.sculpt_state(id);
        let previous_figure = previous.and_then(|p| p.box_shape);
        let mut colision = self.entity_colision.get(&id).copied().unwrap_or(true);
        if let Some(mesh) = &state.mesh {
            self.upload_sculpt_geometry(id, mesh, false);
            // Hollow figures have no box collider; their mesh can.
            if let Some(shape) = &previous_figure
                && !BoxShapeKind::parse(&shape.shape).uses_simple_box_collider()
            {
                colision = shape.collision;
            }
        } else if let Some(shape) = &state.box_shape {
            self.restore_figure_geometry(id, state);
            colision &= BoxShapeKind::parse(&shape.shape).uses_simple_box_collider();
        }
        let Some(meta) = self.save_registry.meta.get_mut(&id) else {
            return;
        };
        meta.path = if state.mesh.is_some() {
            MERGED_MARKER.to_string()
        } else {
            "[Box]".to_string()
        };
        meta.box_shape = state.box_shape.clone();
        meta.merged_mesh = state.mesh.clone();
        self.entity_colision.insert(id, colision);
        self.resync_sculpt_collider(id, colision);
    }

    fn resync_sculpt_collider(&mut self, id: EntityId, colision: bool) {
        if !colision {
            self.physics.remove_entity_body(id);
            return;
        }
        let body_type = if self.physics.has_physics(id) {
            self.physics.get_body_type(id).to_string()
        } else {
            "static".to_string()
        };
        let merged = self
            .save_registry
            .meta
            .get(&id)
            .is_some_and(|meta| meta.merged_mesh.is_some());
        if merged {
            self.set_entity_physics_from_mesh_aabb(id, &body_type);
        } else {
            self.set_entity_physics_from_transform_box(id, &body_type);
        }
    }

    fn announce_sculpt(&mut self, id: EntityId, capped: bool) {
        let Some(meta) = self.save_registry.meta.get(&id) else {
            return;
        };
        let (sculpted, vertices, triangles) = match &meta.merged_mesh {
            Some(mesh) => (
                mesh.origin.is_some(),
                vertex_count(mesh),
                triangle_count(mesh),
            ),
            None => (false, 0, 0),
        };
        send_event(&EngineEvent::ObjectSculpted {
            id,
            sculpted,
            vertices,
            triangles,
            capped,
        });
        if self.selected_entity == Some(id) {
            self.send_entity_selected_event(id);
        }
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    /// Stores the result as one undo step.
    fn commit_sculpt(
        &mut self,
        id: EntityId,
        before: SculptState,
        after: SculptState,
        capped: bool,
    ) {
        self.apply_sculpt_state(id, &after);
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack.push(UndoAction::RestoreSculpt {
            id,
            state: Box::new(before),
        });
        self.announce_sculpt(id, capped);
    }

    /// Applies an undo or redo step and returns its inverse.
    pub(crate) fn swap_sculpt_state(
        &mut self,
        id: EntityId,
        state: &SculptState,
    ) -> Option<Box<SculptState>> {
        let current = self.sculpt_state(id)?;
        self.apply_sculpt_state(id, state);
        self.announce_sculpt(id, false);
        Some(Box::new(current))
    }

    // -- Commands -------------------------------------------------------------

    pub fn sculpt_object_ipc(
        &mut self,
        id: EntityId,
        strokes: &[SculptStroke],
        detail: SculptDetail,
        symmetry: [bool; 3],
    ) {
        if self.is_preview_playing() {
            return error("Objects cannot be sculpted during play");
        }
        if !self.is_sculptable(id) {
            return error(format!(
                "Entity {id} cannot be sculpted: only figures and merged entities can"
            ));
        }
        if strokes.is_empty() || strokes.len() > SCULPT_MAX_STROKES {
            return error(format!("Send 1 to {SCULPT_MAX_STROKES} strokes"));
        }
        self.sculpt_release();
        let (Some(before), Some(mut mesh), Some(t)) = (
            self.sculpt_state(id),
            self.sculpt_source(id),
            self.world.get::<Transform>(id).cloned(),
        ) else {
            return;
        };
        let to_local = t.rotation.inverse();
        let (mut changed, mut capped, mut dabs) = (false, false, 0);
        for stroke in strokes {
            let radius = sculpt_radius(stroke.radius);
            let strength = sculpt_unit(stroke.strength, 0.5);
            let dab = Dab {
                mode: stroke.mode,
                center: to_local * (Vec3::from_array(stroke.position) - t.position),
                radius,
                falloff: sculpt_unit(stroke.falloff, 0.75),
                amount: if stroke.mode.is_blend() {
                    strength
                } else {
                    strength * COMMAND_STEP
                },
                direction: stroke
                    .direction
                    .and_then(|d| (to_local * Vec3::from_array(d)).try_normalize()),
                invert: stroke.invert,
            };
            for _ in 0..stroke.repeat.clamp(1, SCULPT_MAX_REPEAT) {
                for dab in mirrored(dab, symmetry) {
                    if dabs == MAX_COMMAND_DABS {
                        break;
                    }
                    dabs += 1;
                    let result = apply_dab(
                        &mut mesh,
                        t.scale,
                        &dab,
                        detail.target_edge(radius),
                        Limits::default(),
                    );
                    changed |= result.changed;
                    capped |= result.capped;
                }
            }
        }
        if !changed {
            return error("The strokes did not reach the surface of the entity");
        }
        if let Err(message) = mesh.validate() {
            return error(message);
        }
        if dabs == MAX_COMMAND_DABS {
            log::warn!("[sculpt] el lote se cortó en {MAX_COMMAND_DABS} pinceladas");
        }
        let after = SculptState {
            box_shape: None,
            mesh: Some(SharedMergedMesh::new(mesh)),
        };
        self.commit_sculpt(id, before, after, capped);
    }

    pub fn reset_sculpt_ipc(&mut self, id: EntityId) {
        self.sculpt_release();
        let scale = self.world.get::<Transform>(id).map(|t| t.scale.to_array());
        let (Some(before), Some(scale)) = (self.sculpt_state(id), scale) else {
            return error(format!("Entity {id} does not exist"));
        };
        let Some(after) = before
            .mesh
            .as_ref()
            .and_then(|mesh| original_state(mesh, scale))
        else {
            return error(format!("Entity {id} was not sculpted"));
        };
        self.commit_sculpt(id, before, after, false);
    }

    // -- Tool lifecycle -------------------------------------------------------

    #[must_use]
    pub fn sculpt_is_active(&self) -> bool {
        matches!(self.active_tool, ActiveTool::ObjectSculpt { .. })
    }

    pub fn activate_sculpt(&mut self, brush: SculptBrush) {
        self.sculpt_release();
        self.active_tool = ActiveTool::ObjectSculpt {
            brush: brush.clamped(),
            rotate_held: TerraformRotateHeld::default(),
            cursor: None,
        };
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_sculpt_cursor_3d(px, py);
        }
        log::info!("[sculpt] herramienta activa modo={}", brush.mode.key());
    }

    pub fn deactivate_sculpt(&mut self) {
        self.sculpt_release();
        if self.sculpt_is_active() {
            self.active_tool = ActiveTool::None;
            self.tool_overlay_buffer =
                crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        }
    }

    /// ESC in the viewport: leave the tool and notify the editor.
    pub fn cancel_sculpt_tool(&mut self) {
        if !self.sculpt_is_active() {
            return;
        }
        self.deactivate_sculpt();
        send_event(&EngineEvent::ToolCancelled);
    }

    fn sculpt_brush(&self) -> Option<SculptBrush> {
        match &self.active_tool {
            ActiveTool::ObjectSculpt { brush, .. } => Some(*brush),
            _ => None,
        }
    }

    fn refresh_sculpt_cursor(&mut self) {
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_sculpt_cursor_3d(px, py);
        }
    }

    pub fn sculpt_wheel(&mut self, scroll: f32) {
        let ActiveTool::ObjectSculpt { brush, .. } = &mut self.active_tool else {
            return;
        };
        brush.radius = sculpt_radius(brush.radius * (scroll.clamp(-3.0, 3.0) * 0.1).exp());
        self.refresh_sculpt_cursor();
    }

    /// Q/E held: more / less strength.
    pub fn sculpt_key(&mut self, q: bool, pressed: bool, repeat: bool) {
        if let ActiveTool::ObjectSculpt { rotate_held, .. } = &mut self.active_tool {
            if pressed {
                rotate_held.press(q, repeat);
            } else {
                rotate_held.release(q);
            }
        }
    }

    pub fn sculpt_clear_keys(&mut self) {
        if let ActiveTool::ObjectSculpt { rotate_held, .. } = &mut self.active_tool {
            rotate_held.clear();
        }
    }

    /// Nearest sculptable surface under the pixel.
    pub(crate) fn sculpt_hit(&self, pixel_x: f32, pixel_y: f32) -> Option<SculptCursor> {
        let (origin, direction) = self.viewport_ray(pixel_x, pixel_y)?;
        let stroke = self.sculpt_stroke.as_ref();
        let mut best: Option<(f32, SculptCursor)> = None;
        for &id in self.world.entities() {
            if stroke.is_some_and(|s| s.id != id) || !self.is_sculptable(id) {
                continue;
            }
            let (Some(t), Some(meta)) = (
                self.world.get::<Transform>(id),
                self.save_registry.meta.get(&id),
            ) else {
                continue;
            };
            let (min, max) = match (self.world.get::<MeshLocalAabb>(id), &meta.box_shape) {
                (Some(aabb), _) => (aabb.min, aabb.max),
                (None, Some(shape)) => {
                    let (min, max) = shape_local_bounds(BoxShapeKind::parse(&shape.shape));
                    (Vec3::from_array(min), Vec3::from_array(max))
                }
                (None, None) => continue,
            };
            let inverse: Quat = t.rotation.inverse();
            let (o, d) = (inverse * (origin - t.position), inverse * direction);
            // Bounding sphere first: building a figure mesh is not free.
            let center = (min + max) * 0.5 * t.scale;
            let radius = ((max - min) * 0.5 * t.scale).length();
            let along = (center - o).dot(d).max(0.0);
            if (o + d * along).distance(center) > radius {
                continue;
            }
            let figure;
            let mesh: &MergedMesh = match (stroke, &meta.merged_mesh, &meta.box_shape) {
                (Some(s), _, _) => &s.mesh,
                (None, Some(mesh), _) => mesh,
                (None, None, Some(shape)) => {
                    figure = figure_mesh(shape);
                    &figure
                }
                (None, None, None) => continue,
            };
            let Some((distance, normal)) = raycast(mesh, t.scale, o, d) else {
                continue;
            };
            if best.as_ref().is_none_or(|(b, _)| distance < *b) {
                let cursor = SculptCursor {
                    id,
                    point: origin + direction * distance,
                    normal: t.rotation * normal,
                };
                best = Some((distance, cursor));
            }
        }
        best.map(|(_, cursor)| cursor)
    }

    pub fn update_sculpt_cursor_3d(&mut self, pixel_x: f32, pixel_y: f32) {
        let Some(brush) = self.sculpt_brush() else {
            return;
        };
        let hit = self.sculpt_hit(pixel_x, pixel_y);
        if let ActiveTool::ObjectSculpt { cursor, .. } = &mut self.active_tool {
            *cursor = hit;
        }
        let verts = hit.map_or_else(Vec::new, |hit| preview_vertices(hit, brush.radius));
        write_triangles(&self.vulkan, &mut self.tool_overlay_buffer, &verts);
    }

    fn sculpt_cursor(&self) -> Option<SculptCursor> {
        match &self.active_tool {
            ActiveTool::ObjectSculpt { cursor, .. } => *cursor,
            _ => None,
        }
    }

    /// Mouse button pressed: right inverts the brush.
    pub fn sculpt_press(&mut self, invert: bool) {
        if !self.sculpt_is_active() || self.sculpt_stroke.is_some() {
            return;
        }
        self.refresh_sculpt_cursor();
        let Some(cursor) = self.sculpt_cursor() else {
            return;
        };
        let (Some(before), Some(mesh)) =
            (self.sculpt_state(cursor.id), self.sculpt_source(cursor.id))
        else {
            return;
        };
        self.sculpt_stroke = Some(SculptStrokeInProgress {
            id: cursor.id,
            invert,
            before,
            mesh,
            // The first dab lands on the press frame.
            elapsed: DAB_INTERVAL,
            changed: false,
            capped: false,
        });
    }

    /// Mouse button released: closes the stroke as ONE undo entry.
    pub fn sculpt_release(&mut self) {
        let Some(stroke) = self.sculpt_stroke.take() else {
            return;
        };
        if !stroke.changed || self.world.get::<Transform>(stroke.id).is_none() {
            return;
        }
        let after = SculptState {
            box_shape: None,
            mesh: Some(SharedMergedMesh::new(stroke.mesh)),
        };
        self.commit_sculpt(stroke.id, stroke.before, after, stroke.capped);
    }

    /// Per-frame: held Q/E change the strength, held buttons sculpt.
    pub fn sculpt_tick(&mut self) {
        if !self.sculpt_is_active() {
            return;
        }
        if self.is_preview_playing() {
            self.deactivate_sculpt();
            return;
        }
        let dt = self.delta_time.clamp(0.0, 0.05);
        if let ActiveTool::ObjectSculpt {
            brush, rotate_held, ..
        } = &mut self.active_tool
        {
            let change = rotate_held.direction() * SCULPT_STRENGTH_SPEED_PER_S * dt;
            brush.strength = (brush.strength + change).clamp(0.0, 1.0);
        }
        let Some(stroke) = self.sculpt_stroke.as_mut() else {
            return;
        };
        stroke.elapsed = (stroke.elapsed + dt).min(0.1);
        if stroke.elapsed < DAB_INTERVAL {
            return;
        }
        let (id, invert, elapsed) = (stroke.id, stroke.invert, stroke.elapsed);
        stroke.elapsed = 0.0;
        self.refresh_sculpt_cursor();
        let (Some(brush), Some(cursor)) = (self.sculpt_brush(), self.sculpt_cursor()) else {
            return;
        };
        let Some(t) = self.world.get::<Transform>(id).cloned() else {
            self.sculpt_stroke = None;
            return;
        };
        let Some(mut stroke) = self.sculpt_stroke.take() else {
            return;
        };
        let rate = if brush.mode.is_blend() {
            BLEND_PER_S
        } else {
            1.0
        };
        let dab = Dab {
            mode: brush.mode,
            center: t.rotation.inverse() * (cursor.point - t.position),
            radius: brush.radius,
            falloff: brush.falloff,
            amount: brush.strength * rate * elapsed,
            direction: None,
            invert,
        };
        let mut changed = false;
        for dab in mirrored(dab, brush.symmetry) {
            let result = apply_dab(
                &mut stroke.mesh,
                t.scale,
                &dab,
                brush.detail.target_edge(brush.radius),
                Limits::default(),
            );
            changed |= result.changed;
            stroke.capped |= result.capped;
        }
        if changed {
            stroke.changed = true;
            self.upload_sculpt_geometry(id, &stroke.mesh, true);
        }
        self.sculpt_stroke = Some(stroke);
    }
}

/// Disc and rim of the brush on the tangent plane of the hit.
fn preview_vertices(cursor: SculptCursor, radius: f32) -> Vec<GizmoVertex> {
    let normal = cursor.normal.try_normalize().unwrap_or(Vec3::Y);
    let (u, v) = normal.any_orthonormal_pair();
    let center = cursor.point + normal * (radius * 0.04 + 0.005);
    let width = (radius * 0.05).max(0.004);
    let at = |i: usize, r: f32| {
        let angle = std::f32::consts::TAU * i as f32 / PREVIEW_SEGMENTS as f32;
        (center + (u * angle.cos() + v * angle.sin()) * r).to_array()
    };
    let mut verts = Vec::with_capacity(PREVIEW_SEGMENTS * 9);
    let mut tri = |a, b, c, color| {
        for position in [a, b, c] {
            verts.push(GizmoVertex { position, color });
        }
    };
    let inner = (radius - width).max(0.0);
    for i in 0..PREVIEW_SEGMENTS {
        tri(
            center.to_array(),
            at(i, inner),
            at(i + 1, inner),
            FILL_COLOR,
        );
        tri(at(i, inner), at(i, radius), at(i + 1, radius), RING_COLOR);
        tri(
            at(i, inner),
            at(i + 1, radius),
            at(i + 1, inner),
            RING_COLOR,
        );
    }
    verts
}
