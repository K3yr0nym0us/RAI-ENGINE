//! Terraforming tool: sculpt terrain heights with a circular, square or
//! triangular brush.
//!
//! The engine has no editable heightfield grid: worldgen terrain is a set
//! of marching-cubes chunk meshes (local vertices + `scene_offset`, splat
//! atlas texture, static trimesh collider), and the default checker ground
//! is a coarse 20x20 plane. Sculpting therefore displaces the Y of the
//! existing vertices by the brush falloff (shared pure math in
//! `rai_engine_core::terraform`), then rebuilds each affected mesh with
//! recomputed smooth normals and its trimesh collider. UVs, texture
//! indices and materials are preserved untouched, so worldgen splat
//! painting stays intact. Every stroke is recorded as a list of segments
//! (`WorldgenState::terrain_edits`); segments are replayed onto each chunk
//! when it uploads and persisted under `worldGen3d.terraformEdits`.

use glam::Vec3;
use rai_engine_core::terraform::{
    TERRAFORM_DEFAULT_SIZE, TERRAFORM_MAX_SIZE, TERRAFORM_MIN_SIZE, TERRAFORM_RATE_M_PER_S,
    TerraformSegment, TerraformShape, apply_terraform_heights, terraform_outline_points,
};

use crate::engine3d::config_compat::ActiveTool;
use crate::engine3d::ecs::MeshComponent;
use crate::engine3d::engine::State;
use crate::engine3d::gizmo::{GizmoVertex, build_lines_from_vertices};
use crate::engine3d::mesh::Vertex;

/// Local vertex positions of one terrain mesh before a stroke (undo data).
#[derive(Clone)]
pub struct TerraformMeshSnapshot {
    pub entity_id: u32,
    pub mesh_idx: usize,
    pub positions: Vec<[f32; 3]>,
    pub is_ground: bool,
}

/// Stroke in progress while a mouse button is held.
#[derive(Clone)]
pub struct TerraformStrokeInProgress {
    pub sign: i8,
    pub before: Vec<TerraformMeshSnapshot>,
    pub segments: Vec<TerraformSegment>,
}

struct TerrainTarget {
    entity_id: u32,
    mesh_idx: usize,
    is_ground: bool,
    offset: Vec3,
    scale: Vec3,
}

const PREVIEW_LIFT: f32 = 0.2;
const OUTLINE_COLOR: [f32; 4] = [1.0, 0.75, 0.0, 1.0];

pub(crate) fn smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for tri in indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (Some(&p0), Some(&p1), Some(&p2)) =
            (positions.get(i0), positions.get(i1), positions.get(i2))
        else {
            continue;
        };
        let face = (Vec3::from_array(p1) - Vec3::from_array(p0))
            .cross(Vec3::from_array(p2) - Vec3::from_array(p0));
        for i in [i0, i1, i2] {
            if let Some(n) = normals.get_mut(i) {
                *n += face;
            }
        }
    }
    normals
        .iter()
        .map(|n| {
            if n.length_squared() > 1e-12 {
                n.normalize().to_array()
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect()
}

impl State {
    /// Terrain meshes that can be sculpted right now: worldgen chunks, or
    /// the default checker ground when no chunk terrain is spawned.
    fn terraform_targets(&self) -> Vec<TerrainTarget> {
        let mut targets = Vec::new();
        for chunk in self.worldgen.spawned.values() {
            if let Some(mesh_idx) = chunk.mesh_idx {
                targets.push(TerrainTarget {
                    entity_id: chunk.entity_id,
                    mesh_idx,
                    is_ground: false,
                    offset: self.worldgen.scene_offset,
                    scale: Vec3::ONE,
                });
            }
        }
        if targets.is_empty()
            && let Some(entity_id) = self.ground_entity_id()
            && let Some(mesh) = self.world.get::<MeshComponent>(entity_id)
        {
            let transform = self.world.get::<crate::engine3d::ecs::Transform>(entity_id);
            let (offset, scale) = match transform {
                Some(t) => (t.position, Vec3::new(t.scale.x, 1.0, t.scale.z)),
                None => (Vec3::ZERO, Vec3::ONE),
            };
            targets.push(TerrainTarget {
                entity_id,
                mesh_idx: mesh.mesh_idx,
                is_ground: true,
                offset,
                scale,
            });
        }
        targets
    }

    fn target_world_aabb(&self, target: &TerrainTarget) -> Option<(Vec3, Vec3)> {
        let mesh = self.meshes.get(target.mesh_idx)?;
        if mesh.rt_positions.is_empty() {
            return None;
        }
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for p in &mesh.rt_positions {
            let w = target.offset + Vec3::from_array(*p) * target.scale;
            min = min.min(w);
            max = max.max(w);
        }
        Some((min, max))
    }

    /// Snapshots of every target overlapping the segment footprint that is
    /// not already captured in `captured`.
    fn capture_terraform_snapshots(
        &self,
        segment: &TerraformSegment,
        captured: &[(u32, usize)],
    ) -> Vec<TerraformMeshSnapshot> {
        let mut out = Vec::new();
        let lo = Vec3::new(
            segment.center_x - segment.size,
            0.0,
            segment.center_z - segment.size,
        );
        let hi = Vec3::new(
            segment.center_x + segment.size,
            0.0,
            segment.center_z + segment.size,
        );
        for target in self.terraform_targets() {
            if captured.contains(&(target.entity_id, target.mesh_idx)) {
                continue;
            }
            let Some((min, max)) = self.target_world_aabb(&target) else {
                continue;
            };
            if min.x > hi.x || max.x < lo.x || min.z > hi.z || max.z < lo.z {
                continue;
            }
            if let Some(mesh) = self.meshes.get(target.mesh_idx) {
                out.push(TerraformMeshSnapshot {
                    entity_id: target.entity_id,
                    mesh_idx: target.mesh_idx,
                    positions: mesh.rt_positions.clone(),
                    is_ground: target.is_ground,
                });
            }
        }
        out
    }

    /// Rebuilds one mesh from explicit local positions: same UVs/indices,
    /// smooth normals recomputed, collider rebuilt from the new geometry.
    fn rebuild_terrain_mesh(
        &mut self,
        entity_id: u32,
        mesh_idx: usize,
        positions: &[[f32; 3]],
        is_ground: bool,
        offset: Vec3,
        scale: Vec3,
    ) {
        let Some(old) = self.meshes.get(mesh_idx) else {
            return;
        };
        let indices = old.rt_indices.clone();
        let uvs = old.rt_uvs.clone();
        let normals = smooth_normals(positions, &indices);
        let vertices: Vec<Vertex> = positions
            .iter()
            .enumerate()
            .map(|(i, p)| Vertex {
                position: *p,
                normal: normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                uv: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                tangent: [1.0, 0.0, 0.0, 1.0],
            })
            .collect();
        if vertices.is_empty() || indices.is_empty() {
            return;
        }
        let label = format!("terrain-edit-{entity_id}");
        let mesh = crate::engine3d::mesh::upload(&self.vulkan, &vertices, &indices, &label, None);
        if mesh_idx < self.meshes.len() {
            self.meshes[mesh_idx] = mesh;
        } else {
            return;
        }
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for p in positions {
            let v = Vec3::from_array(*p);
            min = min.min(v);
            max = max.max(v);
        }
        self.world
            .insert(entity_id, crate::engine3d::ecs::MeshLocalAabb { min, max });

        // Static trimesh collider with the same winding rule as worldgen
        // chunks: flip triangles whose face normal opposes the vertex normals.
        let mut points: Vec<rapier3d::prelude::Vector> = Vec::with_capacity(vertices.len());
        let mut tris: Vec<[u32; 3]> = Vec::new();
        if is_ground {
            for v in &vertices {
                let w = offset + Vec3::from_array(v.position) * scale;
                points.push(rapier3d::prelude::Vector::new(w.x, w.y, w.z));
            }
            for tri in indices.as_chunks::<3>().0 {
                let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                let (Some(&p0), Some(&p1), Some(&p2)) =
                    (vertices.get(i0), vertices.get(i1), vertices.get(i2))
                else {
                    continue;
                };
                let face = (Vec3::from_array(p1.position) - Vec3::from_array(p0.position))
                    .cross(Vec3::from_array(p2.position) - Vec3::from_array(p0.position));
                if face.y > 0.0 {
                    tris.push([tri[0], tri[1], tri[2]]);
                }
            }
            self.physics
                .set_entity_static_trimesh(entity_id, [0.0, 0.0, 0.0], points, tris);
            // The flat halfspace would swallow the sculpted relief.
            self.physics.remove_static_ground();
            if let Some(t) = self
                .world
                .get_mut::<crate::engine3d::ecs::Transform>(entity_id)
            {
                t.scale.y = 1.0;
            }
        } else {
            for v in &vertices {
                points.push(rapier3d::prelude::Vector::new(
                    v.position[0],
                    v.position[1],
                    v.position[2],
                ));
            }
            for tri in indices.as_chunks::<3>().0 {
                let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                let (Some(&p0), Some(&p1), Some(&p2)) =
                    (vertices.get(i0), vertices.get(i1), vertices.get(i2))
                else {
                    continue;
                };
                let outward = Vec3::from_array(p0.normal)
                    + Vec3::from_array(p1.normal)
                    + Vec3::from_array(p2.normal);
                let face = (Vec3::from_array(p1.position) - Vec3::from_array(p0.position))
                    .cross(Vec3::from_array(p2.position) - Vec3::from_array(p0.position));
                if face.dot(outward) < 0.0 {
                    tris.push([tri[0], tri[2], tri[1]]);
                } else {
                    tris.push([tri[0], tri[1], tri[2]]);
                }
            }
            self.physics
                .set_entity_static_trimesh(entity_id, offset.to_array(), points, tris);
        }
        self.entity_colision.insert(entity_id, true);
    }

    /// Applies one segment to the live meshes. Returns `true` if any vertex moved.
    pub(crate) fn apply_terraform_segment_live(&mut self, segment: &TerraformSegment) -> bool {
        let mut changed_any = false;
        for target in self.terraform_targets() {
            let Some(mesh) = self.meshes.get(target.mesh_idx) else {
                continue;
            };
            let positions = mesh.rt_positions.clone();
            if positions.is_empty() {
                continue;
            }
            let mut heights: Vec<f32> = positions.iter().map(|p| p[1]).collect();
            let xs: Vec<f32> = positions
                .iter()
                .map(|p| target.offset.x + p[0] * target.scale.x)
                .collect();
            let zs: Vec<f32> = positions
                .iter()
                .map(|p| target.offset.z + p[2] * target.scale.z)
                .collect();
            let before = heights.clone();
            apply_terraform_heights(&mut heights, &xs, &zs, segment, -1000.0, 2000.0);
            if heights.iter().zip(&before).all(|(a, b)| a == b) {
                continue;
            }
            let mut new_positions = positions;
            for (p, h) in new_positions.iter_mut().zip(&heights) {
                p[1] = *h;
            }
            self.rebuild_terrain_mesh(
                target.entity_id,
                target.mesh_idx,
                &new_positions,
                target.is_ground,
                target.offset,
                target.scale,
            );
            changed_any = true;
        }
        changed_any
    }

    /// Replays a recorded stroke onto the live meshes (redo / reapply).
    pub fn replay_terraform_stroke_live(&mut self, segments: &[TerraformSegment]) {
        for segment in segments {
            self.apply_terraform_segment_live(segment);
        }
    }

    /// Applies all persisted edits to a CPU chunk before it uploads
    /// (positions in DLL-local space; world XZ = local + `offset`).
    pub fn apply_terrain_edits_to_positions(&self, positions: &mut [[f32; 3]], offset: Vec3) {
        if self.worldgen.terrain_edits.is_empty() {
            return;
        }
        let xs: Vec<f32> = positions.iter().map(|p| offset.x + p[0]).collect();
        let zs: Vec<f32> = positions.iter().map(|p| offset.z + p[2]).collect();
        let mut heights: Vec<f32> = positions.iter().map(|p| p[1]).collect();
        for stroke in &self.worldgen.terrain_edits {
            for segment in stroke {
                apply_terraform_heights(&mut heights, &xs, &zs, segment, -1000.0, 2000.0);
            }
        }
        for (p, h) in positions.iter_mut().zip(&heights) {
            p[1] = *h;
        }
    }

    /// Reapplies all persisted edits to the default ground plane (used after
    /// a scene load, where the ground mesh is recreated pristine).
    pub fn reapply_terrain_edits_to_ground(&mut self) {
        if self.worldgen.terrain_edits.is_empty() || !self.worldgen.spawned.is_empty() {
            return;
        }
        let segments: Vec<TerraformSegment> = self
            .worldgen
            .terrain_edits
            .iter()
            .flatten()
            .copied()
            .collect();
        self.replay_terraform_stroke_live(&segments);
    }

    /// Current positions for the same meshes as `snapshots` (redo capture).
    pub fn terraform_current_snapshots(
        &self,
        snapshots: &[TerraformMeshSnapshot],
    ) -> Vec<TerraformMeshSnapshot> {
        snapshots
            .iter()
            .filter_map(|s| {
                self.meshes
                    .get(s.mesh_idx)
                    .map(|mesh| TerraformMeshSnapshot {
                        entity_id: s.entity_id,
                        mesh_idx: s.mesh_idx,
                        positions: mesh.rt_positions.clone(),
                        is_ground: s.is_ground,
                    })
            })
            .collect()
    }

    /// Restores mesh positions from snapshots (undo), rebuilding meshes and
    /// colliders. Missing meshes (regenerated chunks) are skipped.
    pub fn restore_terraform_snapshots(&mut self, snapshots: &[TerraformMeshSnapshot]) {
        for snapshot in snapshots {
            if snapshot.mesh_idx >= self.meshes.len() {
                continue;
            }
            let target = self
                .terraform_targets()
                .into_iter()
                .find(|t| t.entity_id == snapshot.entity_id && t.mesh_idx == snapshot.mesh_idx);
            let Some(target) = target else {
                continue;
            };
            self.rebuild_terrain_mesh(
                target.entity_id,
                target.mesh_idx,
                &snapshot.positions,
                target.is_ground,
                target.offset,
                target.scale,
            );
        }
    }

    // -- Tool lifecycle -------------------------------------------------------

    #[must_use]
    pub fn terraform_is_active(&self) -> bool {
        matches!(self.active_tool, ActiveTool::Terraform { .. })
    }

    pub fn activate_terraform(&mut self, shape: TerraformShape, size: f32) {
        let size = size.clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE);
        self.active_tool = ActiveTool::Terraform {
            shape,
            size,
            cursor_world: None,
        };
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_terraform_cursor_3d(px, py);
        }
        log::info!(
            "[terraform] herramienta activa figura={} tamaño={size:.2}",
            shape.key()
        );
    }

    /// Finalizes any stroke in progress and leaves the tool (overlay cleared).
    /// Used by ESC, tool switching and play start; sculpted work is kept.
    pub fn deactivate_terraform(&mut self) {
        self.terraform_release();
        if self.terraform_is_active() {
            self.active_tool = ActiveTool::None;
            self.tool_overlay_buffer =
                crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        }
    }

    /// ESC in the viewport: leave the tool and notify the editor.
    pub fn cancel_terraform_tool(&mut self) {
        if !self.terraform_is_active() {
            return;
        }
        self.deactivate_terraform();
        crate::engine3d::ipc::send_event(&crate::engine3d::ipc::EngineEvent::ToolCancelled);
        log::info!("[terraform] herramienta cancelada con Esc");
    }

    pub fn terraform_wheel(&mut self, scroll: f32) {
        let ActiveTool::Terraform { size, .. } = &mut self.active_tool else {
            return;
        };
        let factor = (scroll.clamp(-3.0, 3.0) * 0.1).exp();
        *size = (*size * factor).clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE);
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_terraform_cursor_3d(px, py);
        }
    }

    pub fn update_terraform_cursor_3d(&mut self, pixel_x: f32, pixel_y: f32) {
        let (shape, size) = match &self.active_tool {
            ActiveTool::Terraform { shape, size, .. } => (*shape, *size),
            _ => return,
        };
        let Some(hit) = self.raycast_placement_point(pixel_x, pixel_y) else {
            return;
        };
        if let ActiveTool::Terraform { cursor_world, .. } = &mut self.active_tool {
            *cursor_world = Some(hit);
        }
        let outline = terraform_outline_points(shape, size, 16);
        let mut verts: Vec<GizmoVertex> = Vec::with_capacity(outline.len() * 2);
        let lifted: Vec<[f32; 3]> = outline
            .iter()
            .map(|[dx, dz]| {
                let (x, z) = (hit[0] + dx, hit[2] + dz);
                let y = self.terrain_height_sample(x, z, hit[1]) + PREVIEW_LIFT;
                [x, y, z]
            })
            .collect();
        for i in 0..lifted.len() {
            let a = lifted[i];
            let b = lifted[(i + 1) % lifted.len()];
            verts.push(GizmoVertex {
                position: a,
                color: OUTLINE_COLOR,
            });
            verts.push(GizmoVertex {
                position: b,
                color: OUTLINE_COLOR,
            });
        }
        self.tool_overlay_buffer = build_lines_from_vertices(&self.vulkan, &verts);
    }

    /// Terrain height under a world XZ via a vertical physics raycast;
    /// falls back to the brush centre height when nothing is hit.
    fn terrain_height_sample(&mut self, x: f32, z: f32, fallback_y: f32) -> f32 {
        let origin = Vec3::new(x, 2000.0, z);
        match self
            .physics
            .raycast_first_hit_distance(origin, Vec3::NEG_Y, 4000.0, &[])
        {
            Some(dist) => 2000.0 - dist,
            None => fallback_y,
        }
    }

    /// Mouse button pressed: +1 = raise (left), -1 = lower (right).
    pub fn terraform_press(&mut self, sign: i8) {
        if !self.terraform_is_active() || self.worldgen.terraform_stroke.is_some() {
            return;
        }
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_terraform_cursor_3d(px, py);
        }
        let cursor = match &self.active_tool {
            ActiveTool::Terraform { cursor_world, .. } => *cursor_world,
            _ => None,
        };
        let Some(cursor) = cursor else {
            return;
        };
        let (shape, size) = match &self.active_tool {
            ActiveTool::Terraform { shape, size, .. } => (*shape, *size),
            _ => return,
        };
        let probe = TerraformSegment::new(shape, cursor[0], cursor[2], size, 0.0);
        let before = self.capture_terraform_snapshots(&probe, &[]);
        self.worldgen.terraform_stroke = Some(TerraformStrokeInProgress {
            sign,
            before,
            segments: Vec::new(),
        });
    }

    /// Mouse button released: closes the stroke as ONE undo entry.
    pub fn terraform_release(&mut self) {
        let Some(stroke) = self.worldgen.terraform_stroke.take() else {
            return;
        };
        if stroke.segments.is_empty() {
            return;
        }
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack
            .push(crate::engine3d::engine::UndoAction::RestoreTerraform {
                before: stroke.before,
                stroke: stroke.segments.clone(),
            });
        self.worldgen.terrain_edits.push(stroke.segments);
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    /// Per-frame sculpting while a button is held (called from `State::update`).
    pub fn terraform_tick(&mut self) {
        if !self.terraform_is_active() {
            return;
        }
        if self.is_preview_playing() {
            self.deactivate_terraform();
            return;
        }
        let Some(stroke) = self.worldgen.terraform_stroke.take() else {
            return;
        };
        let mut stroke = stroke;
        let cursor = match &self.active_tool {
            ActiveTool::Terraform { cursor_world, .. } => *cursor_world,
            _ => None,
        };
        let Some(cursor) = cursor else {
            self.worldgen.terraform_stroke = Some(stroke);
            return;
        };
        let (shape, size) = match &self.active_tool {
            ActiveTool::Terraform { shape, size, .. } => (*shape, *size),
            _ => {
                self.worldgen.terraform_stroke = Some(stroke);
                return;
            }
        };
        let dt = self.delta_time.clamp(0.0, 0.05);
        let delta = f32::from(stroke.sign) * TERRAFORM_RATE_M_PER_S * dt;
        if delta != 0.0 {
            let segment = TerraformSegment::new(shape, cursor[0], cursor[2], size, delta);
            // Capture late-entered meshes so undo covers the whole path.
            let captured: Vec<(u32, usize)> = stroke
                .before
                .iter()
                .map(|s| (s.entity_id, s.mesh_idx))
                .collect();
            let mut extra = self.capture_terraform_snapshots(&segment, &captured);
            stroke.before.append(&mut extra);
            if self.apply_terraform_segment_live(&segment) {
                stroke.segments.push(segment);
            }
            // Refresh the preview heights against the sculpted surface.
            if let Some((px, py)) = self.tool_cursor_pixels {
                self.update_terraform_cursor_3d(px, py);
            }
        }
        self.worldgen.terraform_stroke = Some(stroke);
    }

    /// Standalone IPC segment (`terraform_ground`): applied as its own stroke.
    pub fn terraform_ground_ipc(&mut self, segment: TerraformSegment) {
        if segment.delta_height == 0.0 || !segment.delta_height.is_finite() {
            return;
        }
        let before = self.capture_terraform_snapshots(&segment, &[]);
        if before.is_empty() {
            return;
        }
        if self.apply_terraform_segment_live(&segment) {
            if !self.is_applying_undo {
                self.redo_stack.clear();
            }
            self.undo_stack
                .push(crate::engine3d::engine::UndoAction::RestoreTerraform {
                    before,
                    stroke: vec![segment],
                });
            self.worldgen.terrain_edits.push(vec![segment]);
            self.sync_editor_scenes_undo_dirty_to_renderer();
        }
    }

    /// Default brush size when the tool is activated without an explicit size.
    pub(crate) fn terraform_default_size() -> f32 {
        TERRAFORM_DEFAULT_SIZE
    }
}
