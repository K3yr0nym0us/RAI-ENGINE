//! Interactive boolean cut tool and background cut job.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;

use glam::Vec3;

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
use crate::engine3d::merge::cut::{CutGeometry, CutShape, cut_basis, cut_outline, subtract_cut};
use crate::engine3d::merge::data::MergedMesh;

const CUT_OUTLINE_COLOR: [f32; 4] = [0.25, 0.85, 1.0, 1.0];

/// Settings of the interactive cut tool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutToolSettings {
    pub shape: CutShape,
    pub width: f32,
    pub height: f32,
    pub depth: Option<f32>,
    pub rotation_degrees: f32,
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
        Ok(Self {
            shape: checked.shape,
            width: checked.width,
            height: checked.height,
            depth: checked.depth,
            rotation_degrees: checked.rotation_degrees,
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

/// Running background cut. The worker only subtracts the cutter; the engine
/// thread validates the source and updates the entity on completion.
#[derive(Default)]
pub(crate) struct CutJob {
    handle: Option<JoinHandle<Result<MergedMesh, String>>>,
    cancel: Option<Arc<AtomicBool>>,
    done: Option<Arc<AtomicU32>>,
    task_id: Option<String>,
    source: Option<CutSourceFingerprint>,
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
            return;
        };
        let done = self
            .done
            .take()
            .map(|done| done.load(Ordering::Relaxed))
            .unwrap_or(0);
        self.source = None;
        log::warn!("[cut] corte cancelado");
        emit_failed(&task_id, KIND_CUT_ENTITY, done, 2, "Cut cancelled");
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

fn cut_preview_vertices(cursor: SculptCursor, settings: CutToolSettings) -> Vec<GizmoVertex> {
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
    let center = cursor.point - n * 0.004;
    let width = (settings.width.max(settings.height) * 0.012).clamp(0.003, 0.02);
    let mut verts = Vec::new();
    let mut tri = |a: Vec3, b: Vec3, c: Vec3| {
        for position in [a, b, c] {
            verts.push(GizmoVertex {
                position: position.to_array(),
                color: CUT_OUTLINE_COLOR,
            });
        }
    };
    for i in 0..outline.len() {
        let a = outline[i];
        let b = outline[(i + 1) % outline.len()];
        let wa = center + u * a[0] + v * a[1];
        let wb = center + u * b[0] + v * b[1];
        let direction = (wb - wa).normalize_or_zero();
        if direction.length_squared() < 1e-8 {
            continue;
        }
        let side = n.cross(direction).normalize_or_zero() * (width * 0.5);
        let (p0, p1, p2, p3) = (wa - side, wa + side, wb + side, wb - side);
        tri(p0, p1, p2);
        tri(p0, p2, p3);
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

    pub fn activate_cut_tool(&mut self, settings: CutToolSettings) {
        self.active_tool = ActiveTool::Cut {
            settings,
            cursor: None,
        };
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_cut_cursor_3d(px, py);
        }
        log::info!("[cut] herramienta activa forma={}", settings.shape.key());
        send_event(&EngineEvent::CutToolChanged { active: true });
    }

    pub fn deactivate_cut(&mut self) {
        if !self.cut_is_active() {
            return;
        }
        self.active_tool = ActiveTool::None;
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        send_event(&EngineEvent::CutToolChanged { active: false });
    }

    pub fn cancel_cut_tool(&mut self) {
        if !self.cut_is_active() {
            return;
        }
        self.deactivate_cut();
        send_event(&EngineEvent::ToolCancelled);
    }

    pub fn update_cut_cursor_3d(&mut self, pixel_x: f32, pixel_y: f32) {
        let Some(settings) = self.cut_settings() else {
            return;
        };
        let hit = self.sculpt_hit(pixel_x, pixel_y);
        if let ActiveTool::Cut { cursor, .. } = &mut self.active_tool {
            *cursor = hit;
        }
        let verts = hit.map_or_else(Vec::new, |hit| cut_preview_vertices(hit, settings));
        write_triangles(&self.vulkan, &mut self.tool_overlay_buffer, &verts);
    }

    pub(crate) fn refresh_cut_cursor(&mut self) {
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_cut_cursor_3d(px, py);
        }
    }

    /// Left click with the cut tool: cuts the surface under the cursor along
    /// its inward normal.
    pub fn cut_press(&mut self) {
        if !self.cut_is_active() {
            return;
        }
        if self.is_preview_playing() {
            self.deactivate_cut();
            return;
        }
        self.refresh_cut_cursor();
        let (Some(cursor), Some(settings)) = (self.cut_cursor(), self.cut_settings()) else {
            return;
        };
        let normal = (-cursor.normal).try_normalize().unwrap_or(Vec3::NEG_Z);
        self.cut_entity_ipc(cursor.id, settings.geometry(cursor.point, normal));
    }

    /// Per-frame tool maintenance: disabled in play.
    pub fn cut_tick(&mut self) {
        if self.cut_is_active() && self.is_preview_playing() {
            self.deactivate_cut();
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
    ) {
        if !active {
            if self.cut_is_active() {
                self.deactivate_cut();
            } else {
                send_event(&EngineEvent::CutToolChanged { active: false });
            }
            return;
        }
        if self.is_preview_playing() {
            error("The cut tool is disabled during play");
            send_event(&EngineEvent::CutToolChanged { active: false });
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
            self.refresh_cut_cursor();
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
        let task_id = next_task_id(KIND_CUT_ENTITY);
        emit_running(&task_id, KIND_CUT_ENTITY, 0, 2, None);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let done = Arc::new(AtomicU32::new(0));
        let done_worker = Arc::clone(&done);
        let worker_task_id = task_id.clone();
        let spawned = std::thread::Builder::new()
            .name("cut-entity".to_string())
            .spawn(move || {
                let mut progress = TaskProgress::new(worker_task_id, KIND_CUT_ENTITY, 2);
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    subtract_cut(
                        &source_mesh,
                        &transform,
                        &geometry,
                        &cancel_worker,
                        |done, _| {
                            done_worker.store(done, Ordering::Relaxed);
                            progress.report(done);
                        },
                    )
                }))
                .unwrap_or_else(|_| Err("Cut failed unexpectedly".to_string()))
            });
        match spawned {
            Ok(handle) => {
                self.cut_job = CutJob {
                    handle: Some(handle),
                    cancel: Some(cancel),
                    done: Some(done),
                    task_id: Some(task_id),
                    source: Some(source),
                };
            }
            Err(spawn_error) => {
                let message = format!("Cannot start cut thread: {spawn_error}");
                emit_failed(&task_id, KIND_CUT_ENTITY, 0, 2, message.clone());
                error(message);
            }
        }
    }

    /// Applies a finished background cut or reports its failure.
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
        let source = self.cut_job.source.take();
        let result = handle
            .join()
            .unwrap_or_else(|_| Err("Cut failed unexpectedly".to_string()));
        let done = self
            .cut_job
            .done
            .take()
            .map(|done| done.load(Ordering::Relaxed))
            .unwrap_or(0);
        if cancel
            .as_ref()
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
        {
            emit_failed(&task_id, KIND_CUT_ENTITY, done, 2, "Cut cancelled");
            return;
        }
        match result {
            Err(message) => {
                error(message.clone());
                emit_failed(&task_id, KIND_CUT_ENTITY, done, 2, message);
            }
            Ok(mesh) => {
                let Some(source) = source else {
                    emit_failed(&task_id, KIND_CUT_ENTITY, 2, 2, "Cut failed");
                    return;
                };
                if !source.unchanged(self) {
                    let message = format!(
                        "Cannot cut: entity {} was changed or removed while cutting; the original was left untouched",
                        source.id
                    );
                    error(message.clone());
                    emit_failed(&task_id, KIND_CUT_ENTITY, 2, 2, message);
                    return;
                }
                emit_running(&task_id, KIND_CUT_ENTITY, 2, 2, None);
                match self.apply_cut_result(source.id, mesh) {
                    Ok(()) => emit_done(&task_id, KIND_CUT_ENTITY, 2, 2),
                    Err(message) => {
                        error(message.clone());
                        emit_failed(&task_id, KIND_CUT_ENTITY, 2, 2, message);
                    }
                }
            }
        }
    }

    fn apply_cut_result(&mut self, id: EntityId, mesh: MergedMesh) -> Result<(), String> {
        let Some(before) = self.sculpt_state(id) else {
            return Err(format!("Entity {id} no longer exists"));
        };
        let after = SculptState {
            box_shape: None,
            mesh: Some(SharedMergedMesh::new(mesh)),
        };
        self.apply_sculpt_state(id, &after);
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack.push(UndoAction::RestoreSculpt {
            id,
            state: Box::new(before),
        });
        send_event(&EngineEvent::EntityCut {
            source_id: id,
            result_id: id,
        });
        if self.selected_entity == Some(id) {
            self.send_entity_selected_event(id);
        }
        self.sync_editor_scenes_undo_dirty_to_renderer();
        Ok(())
    }

    /// Cancels a running cut and joins its thread (scene/project/play/shutdown).
    pub(crate) fn cancel_cut_entities(&mut self) {
        self.cut_job.cancel_and_join();
    }
}
