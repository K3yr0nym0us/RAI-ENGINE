//! Fuse, copy, paste and delete of several entities, each one a single undo step.

use glam::{Quat, Vec3};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;

use super::config::EntityConfig;
use super::data::SharedMergedMesh;
use super::sources::{figure_solid, merged_solid};
use super::spawn::MergedSpawn;
use super::union::{Material, SourceSolid, union_solids_with_progress};
use crate::engine3d::background::{
    KIND_FUSE_ENTITIES, TaskProgress, emit_done, emit_failed, emit_running, next_task_id,
};
use crate::engine3d::config_3d::model_animation::EntityRetarget;
use crate::engine3d::config_3d::placement_solid::Obb;
use crate::engine3d::ecs::{EntityId, NameComponent, Transform};
use crate::engine3d::engine::{State, UndoAction};
use crate::engine3d::entity_save_meta::entity_path_marker;
use crate::engine3d::ipc::{
    BoxShapeSnapshot, EngineCommand, EngineCommandCommon, EngineEvent, send_event,
};

/// Offset of a paste without a target point, in meters.
const PASTE_OFFSET: f32 = 1.0;

#[derive(Clone)]
enum ClipboardVisual {
    Figure(BoxShapeSnapshot),
    Merged(SharedMergedMesh),
    Model { path: String, kind: String },
}

/// GPU-free description of a copied entity, valid across scene switches.
#[derive(Clone)]
pub struct ClipboardEntry {
    source_id: EntityId,
    visual: ClipboardVisual,
    pub(super) name: String,
    pub(super) transform: Transform,
    category: Option<String>,
    physics: Option<String>,
    config: EntityConfig,
    retarget: EntityRetarget,
    obstacles: Vec<Obb>,
}

fn error(message: impl Into<String>) {
    send_event(&EngineEvent::Error {
        message: message.into(),
    });
}

fn fuse_blocked_message(id: EntityId, reason: &str) -> String {
    if reason == "characters" {
        format!("Entity {id} cannot be fused: characters, NPCs and the player cannot be fused")
    } else {
        format!(
            "Entity {id} cannot be fused: only figures and merged entities can be fused (imported or skinned models are not supported)"
        )
    }
}

const FUSE_CANCELLED_MESSAGE: &str = "Fusion cancelled";

/// Inputs captured on the engine thread before the union runs in the worker.
struct MergeInput {
    solids: Vec<SourceSolid>,
    materials: Vec<Material>,
    name: String,
    colision: bool,
    category: Option<String>,
    sources: Vec<MergeSourceFingerprint>,
}

/// State of each source entity when the fusion started. Any later edit, move
/// or removal aborts the apply so the originals stay untouched.
struct MergeSourceFingerprint {
    id: EntityId,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    name: Option<String>,
    box_shape: Option<BoxShapeSnapshot>,
    merged_mesh: Option<SharedMergedMesh>,
    collision: bool,
    category: Option<String>,
}

impl MergeSourceFingerprint {
    fn capture(state: &State, id: EntityId, collision: bool) -> Result<Self, String> {
        let meta = state
            .save_registry
            .meta
            .get(&id)
            .ok_or("An entity no longer exists")?;
        let transform = state
            .world
            .get::<Transform>(id)
            .ok_or("An entity no longer exists")?;
        Ok(Self {
            id,
            position: transform.position.to_array(),
            rotation: transform.rotation.to_array(),
            scale: transform.scale.to_array(),
            name: state
                .world
                .get::<NameComponent>(id)
                .map(|name| name.name.clone()),
            box_shape: meta.box_shape.clone(),
            merged_mesh: meta.merged_mesh.clone(),
            collision,
            category: meta.entity_category.clone(),
        })
    }

    fn unchanged(&self, state: &State) -> bool {
        if state.fuse_blocker(self.id).is_some() {
            return false;
        }
        let Some(meta) = state.save_registry.meta.get(&self.id) else {
            return false;
        };
        let Some(transform) = state.world.get::<Transform>(self.id) else {
            return false;
        };
        let name = state
            .world
            .get::<NameComponent>(self.id)
            .map(|name| name.name.as_str());
        if name != self.name.as_deref() || meta.entity_category != self.category {
            return false;
        }
        let collision = if let Some(mesh) = &meta.merged_mesh {
            let same = self
                .merged_mesh
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(old, mesh));
            if !same || meta.box_shape.is_some() {
                return false;
            }
            state.entity_colision.get(&self.id).copied().unwrap_or(true)
        } else if let Some(shape) = &meta.box_shape {
            if self.box_shape.as_ref() != Some(shape) || meta.merged_mesh.is_some() {
                return false;
            }
            shape.collision
        } else {
            return false;
        };
        collision == self.collision
            && transform.position.to_array() == self.position
            && transform.rotation.to_array() == self.rotation
            && transform.scale.to_array() == self.scale
    }
}

/// Running boolean fusion job. The worker only computes the union; the engine
/// thread validates the sources and applies the spawn/undo on completion.
#[derive(Default)]
pub(crate) struct FuseJob {
    handle: Option<JoinHandle<Result<MergedSpawn, String>>>,
    cancel: Option<Arc<AtomicBool>>,
    done: Option<Arc<AtomicU32>>,
    task_id: Option<String>,
    ids: Vec<EntityId>,
    sources: Vec<MergeSourceFingerprint>,
    total: u32,
}

impl FuseJob {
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
        let total = std::mem::take(&mut self.total);
        self.ids.clear();
        self.sources.clear();
        log::warn!("[fuse] fusión cancelada");
        emit_failed(
            &task_id,
            KIND_FUSE_ENTITIES,
            done,
            total,
            FUSE_CANCELLED_MESSAGE,
        );
    }
}

impl Drop for FuseJob {
    fn drop(&mut self) {
        self.cancel_and_join();
    }
}

impl State {
    /// Why `id` cannot be fused, or `None` when it can.
    pub fn fuse_blocker(&self, id: EntityId) -> Option<&'static str> {
        if self.play_character_entity == Some(id) || self.entity_is_npc_for(id) {
            return Some("characters");
        }
        match self.save_registry.meta.get(&id) {
            Some(meta) if meta.box_shape.is_some() || meta.merged_mesh.is_some() => None,
            _ => Some("figures_only"),
        }
    }

    pub(crate) fn can_copy(&self, id: EntityId) -> bool {
        if self.play_character_entity == Some(id)
            || self.editor_camera_entity == Some(id)
            || self.sun_entity == Some(id)
        {
            return false;
        }
        self.save_registry.meta.get(&id).is_some_and(|meta| {
            meta.box_shape.is_some()
                || meta.merged_mesh.is_some()
                || entity_path_marker(&meta.path).is_none()
        })
    }

    pub fn has_entity_clipboard(&self) -> bool {
        !self.entity_clipboard.is_empty()
    }

    pub(crate) fn push_group_undo(&mut self, actions: Vec<UndoAction>) {
        if actions.is_empty() {
            return;
        }
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack.push(UndoAction::Group(actions));
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    /// Applies a grouped step backwards and returns its inverse.
    pub(crate) fn revert_group(&mut self, actions: Vec<UndoAction>) -> Vec<UndoAction> {
        let mut inverse = Vec::with_capacity(actions.len());
        for action in actions.into_iter().rev() {
            match action {
                UndoAction::RestoreEntity { snapshot } => {
                    self.restore_entity_from_undo_snapshot(&snapshot);
                    inverse.push(UndoAction::RemoveEntity { snapshot });
                }
                UndoAction::RemoveEntity { snapshot } => {
                    self.remove_entity_now(snapshot.id);
                    inverse.push(UndoAction::RestoreEntity { snapshot });
                }
                UndoAction::SunHidden { hidden } => {
                    inverse.extend(self.change_sun_hidden(hidden));
                }
                UndoAction::RestoreSculpt { id, state } => {
                    if let Some(current) = self.swap_sculpt_state(id, &state) {
                        inverse.push(UndoAction::RestoreSculpt { id, state: current });
                    }
                }
                _ => {}
            }
        }
        inverse
    }

    fn remove_entity_now(&mut self, id: EntityId) {
        self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
            id,
        }));
    }

    /// Removes `ids`, returning the undo steps that bring them back.
    fn remove_for_group(&mut self, ids: &[EntityId]) -> Vec<UndoAction> {
        let mut actions = Vec::new();
        for &id in ids {
            if self.sun_entity == Some(id) {
                actions.extend(self.change_sun_hidden(true));
                continue;
            }
            if let Some(protection) = self.delete_protection(id) {
                error(format!("The {protection} cannot be deleted"));
                continue;
            }
            let snapshot = self.capture_entity_undo_snapshot(id);
            self.remove_entity_now(id);
            actions.extend(snapshot.map(|snapshot| UndoAction::RestoreEntity { snapshot }));
        }
        actions
    }

    pub fn delete_entities(&mut self, ids: &[EntityId]) {
        let actions = self.remove_for_group(ids);
        self.push_group_undo(actions);
        self.clear_selection();
    }

    fn clear_selection(&mut self) {
        self.selected_entity = None;
        self.selected_entities.clear();
        send_event(&EngineEvent::EntityDeselected);
        send_event(&EngineEvent::MultiSelectChanged { ids: Vec::new() });
    }

    pub(crate) fn select_only(&mut self, ids: &[EntityId]) {
        self.selected_entities = ids.to_vec();
        self.selected_entity = ids.first().copied();
        if let Some(id) = self.selected_entity {
            self.send_entity_selected_event(id);
        }
        send_event(&EngineEvent::MultiSelectChanged { ids: ids.to_vec() });
    }

    /// Replaces the entities of `ids` with one holding their boolean union. It
    /// inherits name, scripts and configuration from the first one. The union
    /// runs on a background thread; the originals stay untouched on any
    /// failure or if a source changes before the result can be applied.
    pub fn fuse_entities(&mut self, ids: &[EntityId]) {
        self.poll_fuse_entities();
        let mut unique: Vec<EntityId> = Vec::new();
        for &id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        if unique.len() < 2 {
            return error("Select at least two entities to fuse");
        }
        if self.fuse_job.is_busy() {
            return error("A fusion is already running");
        }
        if let Some((id, reason)) = unique
            .iter()
            .find_map(|&id| self.fuse_blocker(id).map(|reason| (id, reason)))
        {
            return error(fuse_blocked_message(id, reason));
        }
        match self.prepare_merge(&unique) {
            Ok(input) => self.start_fusion(unique, input),
            Err(message) => error(message),
        }
    }

    fn prepare_merge(&self, ids: &[EntityId]) -> Result<MergeInput, String> {
        let mut materials = Vec::new();
        let mut solids = Vec::with_capacity(ids.len());
        let mut sources = Vec::with_capacity(ids.len());
        let mut colision = false;
        for &id in ids {
            let meta = self
                .save_registry
                .meta
                .get(&id)
                .ok_or("An entity no longer exists")?;
            let transform = self
                .world
                .get::<Transform>(id)
                .ok_or("An entity no longer exists")?;
            let source_collision;
            if let Some(mesh) = &meta.merged_mesh {
                source_collision = self.entity_colision.get(&id).copied().unwrap_or(true);
                solids.push(merged_solid(mesh, transform, &mut materials)?);
            } else if let Some(shape) = &meta.box_shape {
                source_collision = shape.collision;
                solids.push(figure_solid(shape, transform, &mut materials)?);
            } else {
                return Err(fuse_blocked_message(id, "figures_only"));
            }
            colision |= source_collision;
            sources.push(MergeSourceFingerprint::capture(self, id, source_collision)?);
        }
        let primary = ids[0];
        Ok(MergeInput {
            solids,
            materials,
            name: self
                .world
                .get::<NameComponent>(primary)
                .map(|name| name.name.clone())
                .unwrap_or_else(|| format!("Entity {primary}")),
            colision,
            category: self
                .save_registry
                .meta
                .get(&primary)
                .and_then(|meta| meta.entity_category.clone()),
            sources,
        })
    }

    fn start_fusion(&mut self, ids: Vec<EntityId>, input: MergeInput) {
        let MergeInput {
            solids,
            materials,
            name,
            colision,
            category,
            sources,
        } = input;
        let total = solids.len() as u32;
        let task_id = next_task_id(KIND_FUSE_ENTITIES);
        emit_running(&task_id, KIND_FUSE_ENTITIES, 0, total, None);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let done = Arc::new(AtomicU32::new(0));
        let done_worker = Arc::clone(&done);
        let worker_task_id = task_id.clone();
        let spawned = std::thread::Builder::new()
            .name("fuse-entities".to_string())
            .spawn(move || {
                let mut progress = TaskProgress::new(worker_task_id, KIND_FUSE_ENTITIES, total);
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let union = union_solids_with_progress(
                        &solids,
                        &materials,
                        &cancel_worker,
                        |done, _| {
                            done_worker.store(done, Ordering::Relaxed);
                            progress.report(done);
                        },
                    )?;
                    Ok(MergedSpawn {
                        id: None,
                        name,
                        position: union.pivot.as_vec3().to_array(),
                        rotation: Quat::IDENTITY.to_array(),
                        scale: [1.0; 3],
                        mesh: Arc::new(union.mesh),
                        colision,
                        category,
                    })
                }))
                .unwrap_or_else(|_| Err("Fusion failed unexpectedly".to_string()))
            });
        match spawned {
            Ok(handle) => {
                self.fuse_job = FuseJob {
                    handle: Some(handle),
                    cancel: Some(cancel),
                    done: Some(done),
                    task_id: Some(task_id),
                    ids,
                    sources,
                    total,
                };
            }
            Err(spawn_error) => {
                let message = format!("Cannot start fusion thread: {spawn_error}");
                emit_failed(&task_id, KIND_FUSE_ENTITIES, 0, total, message.clone());
                error(message);
            }
        }
    }

    /// Applies a finished background fusion or reports its failure.
    pub(crate) fn poll_fuse_entities(&mut self) {
        let Some(handle) = self.fuse_job.handle.as_ref() else {
            return;
        };
        if !handle.is_finished() {
            return;
        }
        let Some(handle) = self.fuse_job.handle.take() else {
            return;
        };
        let Some(task_id) = self.fuse_job.task_id.take() else {
            let _ = handle.join();
            return;
        };
        let cancel = self.fuse_job.cancel.take();
        let total = std::mem::take(&mut self.fuse_job.total);
        let ids = std::mem::take(&mut self.fuse_job.ids);
        let sources = std::mem::take(&mut self.fuse_job.sources);
        let result = handle
            .join()
            .unwrap_or_else(|_| Err("Fusion failed unexpectedly".to_string()));
        let done = self
            .fuse_job
            .done
            .take()
            .map(|done| done.load(Ordering::Relaxed))
            .unwrap_or(0);
        if cancel
            .as_ref()
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
        {
            emit_failed(
                &task_id,
                KIND_FUSE_ENTITIES,
                done,
                total,
                FUSE_CANCELLED_MESSAGE,
            );
            return;
        }
        match result {
            Err(message) => {
                error(message.clone());
                emit_failed(&task_id, KIND_FUSE_ENTITIES, done, total, message);
            }
            Ok(spawn) => {
                if let Some(source) = sources.iter().find(|source| !source.unchanged(self)) {
                    let message = format!(
                        "Cannot fuse: entity {} was changed or removed during fusion; originals were left untouched",
                        source.id
                    );
                    error(message.clone());
                    emit_failed(&task_id, KIND_FUSE_ENTITIES, total, total, message);
                    return;
                }
                emit_running(&task_id, KIND_FUSE_ENTITIES, total, total, None);
                match self.apply_fusion(&ids, spawn) {
                    Ok(()) => emit_done(&task_id, KIND_FUSE_ENTITIES, total, total),
                    Err(message) => {
                        error(message.clone());
                        emit_failed(&task_id, KIND_FUSE_ENTITIES, total, total, message);
                    }
                }
            }
        }
    }

    /// Cancels a running fusion and joins its thread (scene/project/play/shutdown).
    pub(crate) fn cancel_fuse_entities(&mut self) {
        self.fuse_job.cancel_and_join();
    }

    fn apply_fusion(&mut self, ids: &[EntityId], spawn: MergedSpawn) -> Result<(), String> {
        let primary = ids[0];
        let inherited = self.capture_entity_config(primary);
        let mut actions = self.remove_for_group(ids);
        let id = match self.spawn_merged_entity(spawn) {
            Ok(id) => id,
            Err(message) => {
                self.revert_group(actions);
                return Err(message);
            }
        };
        // Collision comes from every part, not only from the first one.
        let colision = self.entity_colision.get(&id).copied();
        self.apply_entity_config(id, &inherited);
        if let Some(colision) = colision {
            self.entity_colision.insert(id, colision);
        }
        send_event(&EngineEvent::EntitiesPasted {
            pairs: vec![[primary, id]],
            from_clipboard: false,
        });
        // Completion event for `wait_for: "entities_merged"`.
        send_event(&EngineEvent::EntitiesMerged {
            parent_id: id,
            child_ids: ids.to_vec(),
        });
        if let Some(snapshot) = self.capture_entity_undo_snapshot(id) {
            actions.push(UndoAction::RemoveEntity { snapshot });
        }
        self.push_group_undo(actions);
        self.select_only(&[id]);
        Ok(())
    }

    pub(super) fn clipboard_entry(&self, id: EntityId) -> Option<ClipboardEntry> {
        if !self.can_copy(id) {
            return None;
        }
        let meta = self.save_registry.meta.get(&id)?;
        let visual = if let Some(mesh) = &meta.merged_mesh {
            ClipboardVisual::Merged(mesh.clone())
        } else if let Some(shape) = &meta.box_shape {
            ClipboardVisual::Figure(shape.clone())
        } else {
            ClipboardVisual::Model {
                path: meta.path.clone(),
                kind: meta.kind.clone(),
            }
        };
        let mut obstacles = Vec::new();
        self.placement_obstacles(id, &mut obstacles);
        let name = self.world.get::<NameComponent>(id)?.name.clone();
        Some(ClipboardEntry {
            source_id: id,
            visual,
            name,
            transform: self.world.get::<Transform>(id)?.clone(),
            category: meta.entity_category.clone(),
            physics: self
                .physics
                .has_physics(id)
                .then(|| self.physics.get_body_type(id).to_string()),
            config: self.capture_entity_config(id),
            retarget: self.entity_retarget_state(id),
            obstacles,
        })
    }

    pub fn copy_entities(&mut self, ids: &[EntityId]) {
        let entries: Vec<ClipboardEntry> = ids
            .iter()
            .filter_map(|&id| self.clipboard_entry(id))
            .collect();
        if entries.is_empty() {
            return error("Nothing in the selection can be copied");
        }
        let source_ids: Vec<EntityId> = entries.iter().map(|entry| entry.source_id).collect();
        send_event(&EngineEvent::EntitiesCopied { ids: source_ids });
        self.entity_clipboard = entries;
    }

    pub(super) fn spawn_clipboard_entry(
        &mut self,
        entry: &ClipboardEntry,
        name: String,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
        colision: bool,
    ) -> Option<EntityId> {
        let id = match &entry.visual {
            ClipboardVisual::Merged(mesh) => self
                .spawn_merged_entity(MergedSpawn {
                    id: None,
                    name,
                    position,
                    rotation,
                    scale,
                    mesh: mesh.clone(),
                    colision,
                    category: entry.category.clone(),
                })
                .map_err(error)
                .ok()?,
            ClipboardVisual::Figure(shape) => {
                self.spawn_user_box_with_shape(&name, position, rotation, shape.clone());
                let id = self.scenario_entities.last().copied()?;
                if let Some(t) = self.world.get_mut::<Transform>(id) {
                    t.scale = Vec3::from_array(scale);
                }
                self.sync_box_shape_with_transform(id);
                if let Some(meta) = self.save_registry.meta.get_mut(&id) {
                    meta.entity_category = entry.category.clone();
                }
                self.entity_colision.insert(id, colision);
                self.reconcile_entity_physics_with_mesh(id);
                // The box spawn records its own undo step; the group owns it.
                self.undo_stack.pop();
                id
            }
            ClipboardVisual::Model { path, kind } => {
                let category = entry
                    .category
                    .clone()
                    .or_else(|| (kind == "character").then(|| "character".to_string()));
                let id = self
                    .spawn_cached_model_from_save(
                        path,
                        position,
                        rotation,
                        scale,
                        Some(&name),
                        category,
                        None,
                        entry.physics.is_some(),
                        entry.physics.as_deref().unwrap_or("static"),
                        None,
                        false,
                    )
                    .map_err(error)
                    .ok()?;
                self.apply_retarget_source_from_restore(id, &entry.retarget.clips);
                self.entity_colision.insert(id, colision);
                self.reconcile_entity_physics_with_mesh(id);
                id
            }
        };
        self.apply_entity_config(id, &entry.config);
        // `apply_entity_config` restores the source collision flag; keep the
        // requested one.
        self.entity_colision.insert(id, colision);
        Some(id)
    }

    fn paste_entry(&mut self, entry: &ClipboardEntry, offset: Vec3) -> Option<EntityId> {
        let name = self.next_numbered_entity_name(&entry.name);
        let position = (entry.transform.position + offset).to_array();
        let rotation = entry.transform.rotation.to_array();
        let scale = entry.transform.scale.to_array();
        let colision = entry.config.colision.unwrap_or(true);
        self.spawn_clipboard_entry(entry, name, position, rotation, scale, colision)
    }

    /// Pastes the clipboard keeping its layout. With `screen`, the group rests
    /// on the aimed surface outside other entities; without it, it is offset.
    pub fn paste_entities(&mut self, screen: Option<[f32; 2]>) {
        let entries = self.entity_clipboard.clone();
        if entries.is_empty() {
            return;
        }
        let offset = match screen.and_then(|[x, y]| self.paste_offset(&entries, x, y)) {
            Some(offset) => offset,
            None => Vec3::new(PASTE_OFFSET, 0.0, PASTE_OFFSET),
        };
        let mut pairs = Vec::new();
        let mut actions = Vec::new();
        for entry in &entries {
            if let Some(id) = self.paste_entry(entry, offset) {
                pairs.push([entry.source_id, id]);
                if let Some(snapshot) = self.capture_entity_undo_snapshot(id) {
                    actions.push(UndoAction::RemoveEntity { snapshot });
                }
            }
        }
        if pairs.is_empty() {
            return;
        }
        let ids: Vec<EntityId> = pairs.iter().map(|p| p[1]).collect();
        send_event(&EngineEvent::EntitiesPasted {
            pairs,
            from_clipboard: true,
        });
        self.push_group_undo(actions);
        self.select_only(&ids);
    }

    fn paste_offset(&mut self, entries: &[ClipboardEntry], x: f32, y: f32) -> Option<Vec3> {
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        for obstacle in entries.iter().flat_map(|e| &e.obstacles) {
            let extent = Vec3::new(
                obstacle.support(Vec3::X),
                obstacle.support(Vec3::Y),
                obstacle.support(Vec3::Z),
            );
            min = min.min(obstacle.center - extent);
            max = max.max(obstacle.center + extent);
        }
        if min.cmpgt(max).any() {
            min = entries[0].transform.position - Vec3::splat(0.5);
            max = entries[0].transform.position + Vec3::splat(0.5);
        }
        let center = (min + max) * 0.5;
        let half = (max - min) * 0.5;
        let spot = self.solve_ghost_spot(
            x,
            y,
            ((-half).to_array(), half.to_array()),
            Quat::IDENTITY,
            Vec3::ONE,
            false,
        )?;
        Some(Vec3::from_array(spot) - center)
    }
}
