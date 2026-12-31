//! Interactive boolean cut tool and background cut job.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;

use glam::Vec3;
use rai_engine_core::terraform::TerraformRotateHeld;
use serde::{Deserialize, Serialize};

use crate::engine3d::background::{
    KIND_CUT_ENTITY, TaskProgress, emit_done, emit_failed, emit_running, next_task_id,
};
use crate::engine3d::config_3d::sculpt::tool::SculptCursor;
use crate::engine3d::config_3d::sculpt::{SculptState, figure_mesh};
use crate::engine3d::config_compat::ActiveTool;
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::{State, UndoAction};
use crate::engine3d::gizmo::{GizmoVertex, write_triangles};
use crate::engine3d::ipc::{BoxShapeSnapshot, EngineEvent, send_event};
use crate::engine3d::merge::SharedMergedMesh;
use crate::engine3d::merge::cut::{
    CutGeometry, CutShape, cut_basis, cut_extrusion_range, cut_intersects_mesh, cut_outline,
    subtract_cut,
};
use crate::engine3d::merge::data::MergedMesh;

const CUT_OUTLINE_COLOR: [f32; 4] = [0.25, 0.85, 1.0, 1.0];
const CUT_PREVIEW_MARGIN: f32 = 0.002;
const CUT_ROTATE_SPEED_DEG_PER_S: f32 = 90.0;
const CUT_RESIZE_RATE_PER_S: f32 = 1.6;
const CUT_RESIZE_FINE_FACTOR: f32 = 0.25;
const CUT_WHEEL_STEP_M: f32 = 0.1;
const CUT_WHEEL_FINE_FACTOR: f32 = 0.25;

/// Interactive limits shared with the editor panel sliders.
pub const CUT_TOOL_SIZE_MIN: f32 = 0.05;
pub const CUT_TOOL_SIZE_MAX: f32 = 10.0;
/// Vertical ghost offset limit in metres.
pub const CUT_TOOL_HEIGHT_LIMIT: f32 = 100.0;

/// Settings of the interactive cut tool.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CutToolSettings {
    pub shape: CutShape,
    pub width: f32,
    pub height: f32,
    pub depth: Option<f32>,
    pub rotation_degrees: f32,
    #[serde(default)]
    pub height_offset: f32,
}

/// Rotation in degrees for a held Q/E direction, frame-rate independent and
/// wrapped to `[-180, 180)`.
pub fn cut_rotation_after(current: f32, direction: f32, dt: f32) -> f32 {
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let next = current + direction * CUT_ROTATE_SPEED_DEG_PER_S * dt;
    (next + 180.0).rem_euclid(360.0) - 180.0
}

/// New size for a held grow/shrink direction, scaled proportionally and
/// clamped to the editor panel limits.
pub fn cut_size_after(current: f32, direction: f32, dt: f32, fine: bool) -> f32 {
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let rate = if fine {
        CUT_RESIZE_RATE_PER_S * CUT_RESIZE_FINE_FACTOR
    } else {
        CUT_RESIZE_RATE_PER_S
    };
    (current * (direction * rate * dt).exp()).clamp(CUT_TOOL_SIZE_MIN, CUT_TOOL_SIZE_MAX)
}

/// Vertical ghost offset after a mouse wheel step.
pub fn cut_wheel_height(current: f32, scroll: f32, fine: bool) -> f32 {
    let scroll = if scroll.is_finite() {
        scroll.clamp(-3.0, 3.0)
    } else {
        0.0
    };
    let step = if fine {
        CUT_WHEEL_STEP_M * CUT_WHEEL_FINE_FACTOR
    } else {
        CUT_WHEEL_STEP_M
    };
    (current + scroll * step).clamp(-CUT_TOOL_HEIGHT_LIMIT, CUT_TOOL_HEIGHT_LIMIT)
}

impl CutToolSettings {
    pub fn validated(self) -> Result<Self, String> {
        let checked = CutGeometry {
            shape: self.shape,
            position: Vec3::ZERO,
            normal: Vec3::NEG_Z,
            width: self.width,
            height: self.height,
            depth: self.depth,
            rotation_degrees: self.rotation_degrees,
        }
        .validated()?;
        if !self.height_offset.is_finite() {
            return Err("Cut height offset must be finite".into());
        }
        Ok(Self {
            shape: checked.shape,
            width: checked.width,
            height: checked.height,
            depth: checked.depth,
            rotation_degrees: checked.rotation_degrees,
            height_offset: self
                .height_offset
                .clamp(-CUT_TOOL_HEIGHT_LIMIT, CUT_TOOL_HEIGHT_LIMIT),
        })
    }

    fn geometry(self, position: Vec3, normal: Vec3) -> CutGeometry {
        CutGeometry {
            shape: self.shape,
            position,
            normal,
            width: self.width,
            height: self.height,
            depth: self.depth,
            rotation_degrees: self.rotation_degrees,
        }
    }
}

struct CutSourceFingerprint {
    id: EntityId,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    box_shape: Option<BoxShapeSnapshot>,
    merged_mesh: Option<SharedMergedMesh>,
}

impl CutSourceFingerprint {
    fn capture(state: &State, id: EntityId) -> Option<Self> {
        let meta = state.save_registry.meta.get(&id)?;
        let transform = state.world.get::<Transform>(id)?;
        Some(Self {
            id,
            position: transform.position.to_array(),
            rotation: transform.rotation.to_array(),
            scale: transform.scale.to_array(),
            box_shape: meta.box_shape.clone(),
            merged_mesh: meta.merged_mesh.clone(),
        })
    }

    fn unchanged(&self, state: &State) -> bool {
        let Some(meta) = state.save_registry.meta.get(&self.id) else {
            return false;
        };
        let Some(transform) = state.world.get::<Transform>(self.id) else {
            return false;
        };
        let same_mesh = match (&self.merged_mesh, &meta.merged_mesh) {
            (None, None) => true,
            (Some(old), Some(current)) => Arc::ptr_eq(old, current),
            _ => false,
        };
        same_mesh
            && meta.box_shape == self.box_shape
            && transform.position.to_array() == self.position
            && transform.rotation.to_array() == self.rotation
            && transform.scale.to_array() == self.scale
    }
}

struct CutTarget {
    id: EntityId,
    transform: Transform,
    mesh: MergedMesh,
    source: CutSourceFingerprint,
}

struct CutOutcome {
    id: EntityId,
    source: CutSourceFingerprint,
    result: Result<MergedMesh, String>,
}

/// Running background cut. The worker subtracts the cutter from every target;
/// the engine thread validates each source and updates the entities together.
#[derive(Default)]
pub(crate) struct CutJob {
    handle: Option<JoinHandle<Vec<CutOutcome>>>,
    cancel: Option<Arc<AtomicBool>>,
    done: Option<Arc<AtomicU32>>,
    task_id: Option<String>,
    total: u32,
}

impl CutJob {
    fn is_busy(&self) -> bool {
        self.handle.is_some()
    }

    fn cancel_and_join(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        let Some(task_id) = self.task_id.take() else {
            self.total = 0;
            return;
        };
        let done = self
            .done
            .take()
            .map(|done| done.load(Ordering::Relaxed))
            .unwrap_or(0);
        let total = self.total.max(2);
        self.total = 0;
        log::warn!("[cut] corte cancelado");
        emit_failed(&task_id, KIND_CUT_ENTITY, done, total, "Cut cancelled");
    }
}

impl Drop for CutJob {
    fn drop(&mut self) {
        self.cancel_and_join();
    }
}

fn error(message: impl Into<String>) {
    send_event(&EngineEvent::Error {
        message: message.into(),
    });
}

fn push_quad(verts: &mut Vec<GizmoVertex>, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 4]) {
    for position in [a, b, c, a, c, d] {
        verts.push(GizmoVertex {
            position: position.to_array(),
            color,
        });
    }
}

fn cut_preview_vertices(
    cursor: SculptCursor,
    settings: CutToolSettings,
    range: (f32, f32),
) -> Vec<GizmoVertex> {
    let Some((u, v, n)) = cut_basis(-cursor.normal) else {
        return Vec::new();
    };
    let outline = cut_outline(
        settings.shape,
        settings.width,
        settings.height,
        settings.rotation_degrees,
    );
    if outline.len() < 3 {
        return Vec::new();
    }
    let position = cursor.point + Vec3::Y * settings.height_offset;
    let along = position.dot(n);
    let (start, end) = range;
    let width = (settings.width.max(settings.height) * 0.012).clamp(0.003, 0.02);
    let mut verts = Vec::new();
    for cap in [start, end] {
        let offset = cap - along;
        for i in 0..outline.len() {
            let a = outline[i];
            let b = outline[(i + 1) % outline.len()];
            let wa = position + u * a[0] + v * a[1] + n * offset;
            let wb = position + u * b[0] + v * b[1] + n * offset;
            let direction = (wb - wa).normalize_or_zero();
            if direction.length_squared() < 1e-8 {
                continue;
            }
            let side = n.cross(direction).normalize_or_zero() * (width * 0.5);
            push_quad(
                &mut verts,
                wa - side,
                wa + side,
                wb + side,
                wb - side,
                CUT_OUTLINE_COLOR,
            );
        }
    }
    let step = if settings.shape == CutShape::Circle {
        6
    } else {
        1
    };
    for i in (0..outline.len()).step_by(step) {
        let p = outline[i];
        let a = position + u * p[0] + v * p[1] + n * (start - along);
        let b = position + u * p[0] + v * p[1] + n * (end - along);
        let direction = (b - a).normalize_or_zero();
        if direction.length_squared() < 1e-8 {
            continue;
        }
        let side = u.cross(direction).normalize_or_zero() * (width * 0.5);
        push_quad(
            &mut verts,
            a - side,
            a + side,
            b + side,
            b - side,
            CUT_OUTLINE_COLOR,
        );
    }
    verts
}

impl State {
    pub fn cut_is_active(&self) -> bool {
        matches!(self.active_tool, ActiveTool::Cut { .. })
    }

    fn cut_settings(&self) -> Option<CutToolSettings> {
        match &self.active_tool {
            ActiveTool::Cut { settings, .. } => Some(*settings),
            _ => None,
        }
    }

    fn cut_cursor(&self) -> Option<SculptCursor> {
        match &self.active_tool {
            ActiveTool::Cut { cursor, .. } => *cursor,
            _ => None,
        }
    }

    fn emit_cut_settings(&self) {
        if let Some(settings) = self.cut_settings() {
            send_event(&EngineEvent::CutToolChanged {
                active: true,
                settings: Some(settings),
            });
        }
    }

    pub fn activate_cut_tool(&mut self, settings: CutToolSettings) {
        self.active_tool = ActiveTool::Cut {
            settings,
            cursor: None,
            rotate_held: TerraformRotateHeld::default(),
            resize_held: TerraformRotateHeld::default(),
        };
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_cut_cursor_3d(px, py);
        }
        log::info!("[cut] herramienta activa forma={}", settings.shape.key());
        send_event(&EngineEvent::CutToolChanged {
            active: true,
            settings: Some(settings),
        });
    }

    pub fn deactivate_cut(&mut self) {
        if !self.cut_is_active() {
            return;
        }
        self.active_tool = ActiveTool::None;
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        send_event(&EngineEvent::CutToolChanged {
            active: false,
            settings: None,
        });
    }

    pub fn cancel_cut_tool(&mut self) {
        if !self.cut_is_active() {
            return;
        }
        self.deactivate_cut();
        send_event(&EngineEvent::ToolCancelled);
    }

    fn target_cut_range(
        &self,
        id: EntityId,
        position: Vec3,
        normal: Vec3,
        depth: Option<f32>,
    ) -> Option<(f32, f32)> {
        let meta = self.save_registry.meta.get(&id)?;
        let transform = self.world.get::<Transform>(id)?;
        if let Some(mesh) = &meta.merged_mesh {
            return cut_extrusion_range(mesh.as_ref(), transform, position, normal, depth);
        }
        let shape = meta.box_shape.as_ref()?;
        let mesh = figure_mesh(shape);
        cut_extrusion_range(&mesh, transform, position, normal, depth)
    }

    pub(crate) fn rebuild_cut_preview(&mut self) {
        let Some(cursor) = self.cut_cursor() else {
            write_triangles(&self.vulkan, &mut self.tool_overlay_buffer, &[]);
            return;
        };
        let Some(settings) = self.cut_settings() else {
            write_triangles(&self.vulkan, &mut self.tool_overlay_buffer, &[]);
            return;
        };
        let normal = (-cursor.normal).try_normalize().unwrap_or(Vec3::NEG_Z);
        let position = cursor.point + Vec3::Y * settings.height_offset;
        let range = self
            .target_cut_range(cursor.id, position, normal, settings.depth)
            .unwrap_or_else(|| {
                let along = position.dot(normal);
                (
                    along - CUT_PREVIEW_MARGIN,
                    along + settings.depth.unwrap_or(1.0).max(0.01),
                )
            });
        let verts = cut_preview_vertices(cursor, settings, range);
        write_triangles(&self.vulkan, &mut self.tool_overlay_buffer, &verts);
    }

    pub fn update_cut_cursor_3d(&mut self, pixel_x: f32, pixel_y: f32) {
        if !self.cut_is_active() {
            return;
        }
        let hit = self.sculpt_hit(pixel_x, pixel_y);
        if let ActiveTool::Cut { cursor, .. } = &mut self.active_tool {
            *cursor = hit;
        }
        self.rebuild_cut_preview();
    }

    pub(crate) fn refresh_cut_cursor(&mut self) {
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_cut_cursor_3d(px, py);
        }
    }

    pub fn cut_wheel(&mut self, scroll: f32, fine: bool) {
        let ActiveTool::Cut { settings, .. } = &mut self.active_tool else {
            return;
        };
        let next = cut_wheel_height(settings.height_offset, scroll, fine);
        if next == settings.height_offset {
            return;
        }
        settings.height_offset = next;
        self.rebuild_cut_preview();
        self.emit_cut_settings();
    }

    pub fn cut_press_rotate(&mut self, q: bool, repeat: bool) {
        if let ActiveTool::Cut { rotate_held, .. } = &mut self.active_tool {
            rotate_held.press(q, repeat);
        }
    }

    pub fn cut_release_rotate(&mut self, q: bool) {
        if let ActiveTool::Cut { rotate_held, .. } = &mut self.active_tool {
            rotate_held.release(q);
        }
    }

    pub fn cut_press_resize(&mut self, grow: bool, repeat: bool) {
        if let ActiveTool::Cut { resize_held, .. } = &mut self.active_tool {
            resize_held.press(grow, repeat);
        }
    }

    pub fn cut_release_resize(&mut self, grow: bool) {
        if let ActiveTool::Cut { resize_held, .. } = &mut self.active_tool {
            resize_held.release(grow);
        }
    }

    pub fn cut_clear_keys(&mut self) {
        if let ActiveTool::Cut {
            rotate_held,
            resize_held,
            ..
        } = &mut self.active_tool
        {
            rotate_held.clear();
            resize_held.clear();
        }
    }

    fn report_unsupported_entity(&self, id: EntityId) {
        let name = self.world.name(id).unwrap_or("Entity").to_string();
        error(format!(
            "Cannot cut '{name}': only figures and merged entities can be cut (imported or skinned models are not supported)"
        ));
    }

    fn report_unsupported_cut_target(&mut self) {
        let Some((px, py)) = self.tool_cursor_pixels else {
            return;
        };
        let Some(id) = self.ray_cast(px, py) else {
            return;
        };
        if !self.is_sculptable(id) {
            self.report_unsupported_entity(id);
        }
    }

    fn cut_targets_for(&self, geometry: &CutGeometry) -> Vec<CutTarget> {
        let ids: Vec<EntityId> = self.world.entities().to_vec();
        let mut targets = Vec::new();
        for id in ids {
            if !self.is_sculptable(id) {
                continue;
            }
            let Some(meta) = self.save_registry.meta.get(&id) else {
                continue;
            };
            let Some(transform) = self.world.get::<Transform>(id).cloned() else {
                continue;
            };
            let figure;
            let mesh: &MergedMesh = if let Some(mesh) = &meta.merged_mesh {
                mesh.as_ref()
            } else if let Some(shape) = &meta.box_shape {
                figure = figure_mesh(shape);
                &figure
            } else {
                continue;
            };
            if !cut_intersects_mesh(mesh, &transform, geometry) {
                continue;
            }
            let Some(source) = CutSourceFingerprint::capture(self, id) else {
                continue;
            };
            targets.push(CutTarget {
                id,
                transform,
                mesh: mesh.clone(),
                source,
            });
        }
        targets
    }

    /// Left click with the cut tool: cuts every cuttable solid under the ghost.
    pub fn cut_press(&mut self) {
        if !self.cut_is_active() {
            return;
        }
        if self.is_preview_playing() {
            self.deactivate_cut();
            return;
        }
        self.poll_cut_entities();
        if self.cut_job.is_busy() {
            return error("A cut is already running");
        }
        self.refresh_cut_cursor();
        let cursor_pixels = self.tool_cursor_pixels;
        if let Some((px, py)) = cursor_pixels
            && let Some(id) = self.ray_cast(px, py)
            && !self.is_sculptable(id)
        {
            self.report_unsupported_entity(id);
            return;
        }
        let Some(cursor) = self.cut_cursor() else {
            self.report_unsupported_cut_target();
            return;
        };
        let Some(settings) = self.cut_settings() else {
            return;
        };
        let normal = (-cursor.normal).try_normalize().unwrap_or(Vec3::NEG_Z);
        let position = cursor.point + Vec3::Y * settings.height_offset;
        let geometry = match settings.geometry(position, normal).validated() {
            Ok(geometry) => geometry,
            Err(message) => return error(message),
        };
        let targets = self.cut_targets_for(&geometry);
        if targets.is_empty() {
            return error("The cut does not intersect any figure or merged entity");
        }
        self.start_cut_job(targets, geometry);
    }

    /// Per-frame tool maintenance: disabled in play, integrates held keys.
    pub fn cut_tick(&mut self) {
        if !self.cut_is_active() {
            return;
        }
        if self.is_preview_playing() {
            self.deactivate_cut();
            return;
        }
        let dt = self.delta_time.clamp(0.0, 0.05);
        let fine = self.shift_held;
        let mut changed = false;
        if let ActiveTool::Cut {
            settings,
            rotate_held,
            resize_held,
            ..
        } = &mut self.active_tool
        {
            let rotation_direction = rotate_held.direction();
            if rotation_direction != 0.0 {
                let next = cut_rotation_after(settings.rotation_degrees, rotation_direction, dt);
                if next != settings.rotation_degrees {
                    settings.rotation_degrees = next;
                    changed = true;
                }
            }
            let resize_direction = resize_held.direction();
            if resize_direction != 0.0 {
                let width = cut_size_after(settings.width, resize_direction, dt, fine);
                let height = cut_size_after(settings.height, resize_direction, dt, fine);
                if width != settings.width || height != settings.height {
                    settings.width = width;
                    settings.height = height;
                    changed = true;
                }
            }
        }
        if changed {
            self.rebuild_cut_preview();
            self.emit_cut_settings();
        }
    }

    pub fn set_cut_tool_ipc(
        &mut self,
        active: bool,
        shape: &str,
        width: f32,
        height: f32,
        depth: Option<f32>,
        rotation_degrees: f32,
        height_offset: f32,
    ) {
        if !active {
            if self.cut_is_active() {
                self.deactivate_cut();
            } else {
                send_event(&EngineEvent::CutToolChanged {
                    active: false,
                    settings: None,
                });
            }
            return;
        }
        if self.is_preview_playing() {
            error("The cut tool is disabled during play");
            send_event(&EngineEvent::CutToolChanged {
                active: false,
                settings: None,
            });
            return;
        }
        let shape = match CutShape::parse(shape) {
            Ok(shape) => shape,
            Err(message) => return error(message),
        };
        let settings = match (CutToolSettings {
            shape,
            width,
            height,
            depth,
            rotation_degrees,
            height_offset,
        })
        .validated()
        {
            Ok(settings) => settings,
            Err(message) => return error(message),
        };
        if self.cut_is_active() {
            if let ActiveTool::Cut {
                settings: current, ..
            } = &mut self.active_tool
            {
                *current = settings;
            }
            self.rebuild_cut_preview();
            log::info!(
                "[cut] herramienta actualizada forma={}",
                settings.shape.key()
            );
            return;
        }
        self.cancel_active_editor_tool();
        self.activate_cut_tool(settings);
    }

    /// Cuts a figure or merged entity, on a background thread.
    pub fn cut_entity_ipc(&mut self, id: EntityId, geometry: CutGeometry) {
        if self.is_preview_playing() {
            return error("Entities cannot be cut during play");
        }
        self.poll_cut_entities();
        if self.cut_job.is_busy() {
            return error("A cut is already running");
        }
        let geometry = match geometry.validated() {
            Ok(geometry) => geometry,
            Err(message) => return error(message),
        };
        if !self.is_sculptable(id) {
            if self.world.get::<Transform>(id).is_none()
                || self.save_registry.meta.get(&id).is_none()
            {
                return error(format!("Entity {id} does not exist"));
            }
            return error(format!(
                "Entity {id} cannot be cut: only figures and merged entities can be cut (imported or skinned models are not supported)"
            ));
        }
        let Some(meta) = self.save_registry.meta.get(&id) else {
            return error(format!("Entity {id} does not exist"));
        };
        let source_mesh = if let Some(mesh) = &meta.merged_mesh {
            (**mesh).clone()
        } else if let Some(shape) = &meta.box_shape {
            figure_mesh(shape)
        } else {
            return error(format!(
                "Entity {id} cannot be cut: only figures and merged entities can be cut"
            ));
        };
        if let Err(message) = source_mesh.validate() {
            return error(message);
        }
        let Some(transform) = self.world.get::<Transform>(id).cloned() else {
            return error(format!("Entity {id} does not exist"));
        };
        let Some(source) = CutSourceFingerprint::capture(self, id) else {
            return error(format!("Entity {id} does not exist"));
        };
        let target = CutTarget {
            id,
            transform,
            mesh: source_mesh,
            source,
        };
        self.start_cut_job(vec![target], geometry);
    }

    fn start_cut_job(&mut self, targets: Vec<CutTarget>, geometry: CutGeometry) {
        if targets.is_empty() {
            return;
        }
        let total = u32::try_from(targets.len().saturating_mul(2)).unwrap_or(u32::MAX);
        let task_id = next_task_id(KIND_CUT_ENTITY);
        emit_running(&task_id, KIND_CUT_ENTITY, 0, total, None);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let done = Arc::new(AtomicU32::new(0));
        let done_worker = Arc::clone(&done);
        let worker_task_id = task_id.clone();
        let spawned = std::thread::Builder::new()
            .name("cut-entity".to_string())
            .spawn(move || {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let mut progress = TaskProgress::new(worker_task_id, KIND_CUT_ENTITY, total);
                    let mut outcomes = Vec::with_capacity(targets.len());
                    for (index, target) in targets.into_iter().enumerate() {
                        let base = (index as u32).saturating_mul(2);
                        let result = subtract_cut(
                            &target.mesh,
                            &target.transform,
                            &geometry,
                            &cancel_worker,
                            |done, _| {
                                let done = base + done.min(2);
                                done_worker.store(done, Ordering::Relaxed);
                                progress.report(done);
                            },
                        );
                        outcomes.push(CutOutcome {
                            id: target.id,
                            source: target.source,
                            result,
                        });
                    }
                    outcomes
                }))
                .unwrap_or_default()
            });
        match spawned {
            Ok(handle) => {
                self.cut_job = CutJob {
                    handle: Some(handle),
                    cancel: Some(cancel),
                    done: Some(done),
                    task_id: Some(task_id),
                    total,
                };
            }
            Err(spawn_error) => {
                let message = format!("Cannot start cut thread: {spawn_error}");
                emit_failed(&task_id, KIND_CUT_ENTITY, 0, total, message.clone());
                error(message);
            }
        }
    }

    /// Applies finished background cuts or reports their failure.
    pub(crate) fn poll_cut_entities(&mut self) {
        let Some(handle) = self.cut_job.handle.as_ref() else {
            return;
        };
        if !handle.is_finished() {
            return;
        }
        let Some(handle) = self.cut_job.handle.take() else {
            return;
        };
        let Some(task_id) = self.cut_job.task_id.take() else {
            let _ = handle.join();
            return;
        };
        let cancel = self.cut_job.cancel.take();
        let total = self.cut_job.total.max(2);
        let done = self
            .cut_job
            .done
            .take()
            .map(|done| done.load(Ordering::Relaxed))
            .unwrap_or(0);
        let outcomes = handle.join().unwrap_or_default();
        if cancel
            .as_ref()
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
        {
            emit_failed(&task_id, KIND_CUT_ENTITY, done, total, "Cut cancelled");
            return;
        }
        if outcomes.is_empty() {
            emit_failed(&task_id, KIND_CUT_ENTITY, done, total, "Cut failed");
            return;
        }
        let mut results = Vec::new();
        let mut first_error: Option<String> = None;
        for outcome in outcomes {
            if !outcome.source.unchanged(self) {
                let message = format!(
                    "Cannot cut: entity {} was changed or removed while cutting; the original was left untouched",
                    outcome.id
                );
                error(message.clone());
                first_error.get_or_insert(message);
                continue;
            }
            match outcome.result {
                Ok(mesh) => results.push((outcome.id, mesh)),
                Err(message) => {
                    error(message.clone());
                    first_error.get_or_insert(message);
                }
            }
        }
        if results.is_empty() {
            let message = first_error.unwrap_or_else(|| "Cut failed".to_string());
            emit_failed(&task_id, KIND_CUT_ENTITY, done, total, message);
            return;
        }
        emit_running(&task_id, KIND_CUT_ENTITY, total, total, None);
        match self.apply_cut_results(results) {
            Ok(()) => emit_done(&task_id, KIND_CUT_ENTITY, total, total),
            Err(message) => {
                error(message.clone());
                emit_failed(&task_id, KIND_CUT_ENTITY, total, total, message);
            }
        }
    }

    fn apply_cut_results(&mut self, results: Vec<(EntityId, MergedMesh)>) -> Result<(), String> {
        let mut prepared = Vec::with_capacity(results.len());
        for (id, mesh) in results {
            let Some(before) = self.sculpt_state(id) else {
                return Err(format!("Entity {id} no longer exists"));
            };
            prepared.push((id, before, mesh));
        }
        let mut undo_actions = Vec::with_capacity(prepared.len());
        let mut cut_ids = Vec::with_capacity(prepared.len());
        for (id, before, mesh) in prepared {
            let after = SculptState {
                box_shape: None,
                mesh: Some(SharedMergedMesh::new(mesh)),
            };
            self.apply_sculpt_state(id, &after);
            undo_actions.push(UndoAction::RestoreSculpt {
                id,
                state: Box::new(before),
            });
            cut_ids.push(id);
        }
        if cut_ids.is_empty() {
            return Ok(());
        }
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        let action = if undo_actions.len() == 1 {
            undo_actions.remove(0)
        } else {
            UndoAction::Group(undo_actions)
        };
        self.undo_stack.push(action);
        for id in cut_ids {
            send_event(&EngineEvent::EntityCut {
                source_id: id,
                result_id: id,
            });
            if self.selected_entity == Some(id) {
                self.send_entity_selected_event(id);
            }
        }
        self.sync_editor_scenes_undo_dirty_to_renderer();
        Ok(())
    }

    /// Cancels a running cut and joins its thread (scene/project/play/shutdown).
    pub(crate) fn cancel_cut_entities(&mut self) {
        self.cut_job.cancel_and_join();
    }
}

#[cfg(test)]
#[path = "cut_tests.rs"]
mod tests;
