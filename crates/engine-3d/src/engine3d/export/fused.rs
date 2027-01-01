//! Virtual fused export: boolean-union the selected pieces in memory, feed the
//! fused mesh to the GLB exporter and never insert anything into the scene.
//!
//! The snapshot is built on the engine thread (same CPU cost as `fuse_entities`);
//! the boolean union and the texture/GLB work run on the export worker thread
//! and reuse the exact same union and export pipelines, so the file matches
//! "fuse then export" while entity ids, undo/redo, dirty state, saves, lists,
//! physics and queries stay untouched.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::Vec3;

use super::geometry::{self, CollectedScene};
use super::{
    ExportSnapshot, emit_glb_export, execute_export_with_progress, export_progress_total,
    validate_export_target,
};
use crate::engine3d::background::{
    KIND_EXPORT_GLB, TaskProgress, emit_done, emit_failed, emit_running, next_task_id,
};
use crate::engine3d::ecs::{EntityId, NameComponent, SurfacePbr, Transform, World};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::EntitySaveRegistry;
use crate::engine3d::merge::sources::{figure_solid, merged_solid};
use crate::engine3d::merge::union::{Material, SourceSolid, Union, union_solids_with_progress};

/// Inputs captured on the engine thread before the union runs in the worker.
pub(crate) struct FusedExportInput {
    path: PathBuf,
    extract_dir: Option<PathBuf>,
    max_texture_side: u32,
    pub(super) solids: Vec<SourceSolid>,
    pub(super) materials: Vec<Material>,
    name: String,
    pbr: Option<SurfacePbr>,
    /// Animated pieces kept as separate nodes (never merged into the union).
    separate: geometry::CollectedScene,
    piece_clips: Vec<crate::engine3d::config_3d::piece_animation::PieceAnimationClip>,
}

fn export_fused_blocked_message(id: EntityId, reason: &str) -> String {
    if reason == "characters" {
        format!(
            "Entity {id} cannot be exported fused: characters, NPCs and the player cannot be fused"
        )
    } else {
        format!(
            "Entity {id} cannot be exported fused: only figures and merged entities can be fused (imported or skinned models are not supported)"
        )
    }
}

/// Captures the geometry of `entity_ids` as world-space union inputs without
/// creating, removing or modifying anything. Any piece that cannot be fused is
/// reported explicitly (never dropped).
#[cfg(test)]
pub(crate) fn prepare_fused_world_export(
    world: &World,
    save_registry: &EntitySaveRegistry,
    entity_ids: &[EntityId],
    path: &Path,
    extract_dir: Option<&Path>,
    max_texture_side: Option<u32>,
) -> Result<FusedExportInput, String> {
    prepare_fused_world_export_with_clips(
        world,
        save_registry,
        entity_ids,
        path,
        extract_dir,
        max_texture_side,
        &[],
    )
}

pub(crate) fn prepare_fused_world_export_with_clips(
    world: &World,
    save_registry: &EntitySaveRegistry,
    entity_ids: &[EntityId],
    path: &Path,
    extract_dir: Option<&Path>,
    max_texture_side: Option<u32>,
    piece_clips: &[crate::engine3d::config_3d::piece_animation::PieceAnimationClip],
) -> Result<FusedExportInput, String> {
    let max_texture_side =
        validate_export_target(path, save_registry, extract_dir, max_texture_side)?;
    let mut unique: Vec<EntityId> = Vec::new();
    for &id in entity_ids {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    if unique.len() < 2 {
        return Err("Select at least two entities to export fused".to_string());
    }
    let is_animated = |id: EntityId| {
        piece_clips
            .iter()
            .any(|clip| clip.tracks.iter().any(|track| track.entity_id == id))
    };
    let (animated_ids, static_ids): (Vec<EntityId>, Vec<EntityId>) =
        unique.iter().copied().partition(|&id| is_animated(id));
    let mut materials = Vec::new();
    let mut solids = Vec::with_capacity(static_ids.len());
    for &id in &static_ids {
        let Some(meta) = save_registry.meta.get(&id) else {
            return Err(format!(
                "Entity {id} cannot be exported fused: it no longer exists"
            ));
        };
        let Some(transform) = world.get::<Transform>(id) else {
            return Err(format!(
                "Entity {id} cannot be exported fused: it has no transform"
            ));
        };
        let solid = if let Some(mesh) = &meta.merged_mesh {
            merged_solid(mesh, transform, &mut materials)
        } else if let Some(shape) = &meta.box_shape {
            figure_solid(shape, transform, &mut materials)
        } else {
            return Err(export_fused_blocked_message(id, "figures_only"));
        };
        solids.push(
            solid.map_err(|reason| format!("Entity {id} cannot be exported fused: {reason}"))?,
        );
    }
    let primary = static_ids
        .first()
        .or_else(|| animated_ids.first())
        .copied()
        .unwrap_or(unique[0]);
    let name = world
        .get::<NameComponent>(primary)
        .map(|component| component.name.clone())
        .unwrap_or_else(|| format!("Entity {primary}"));
    // Fusion inherits the primary entity's SurfacePbr, which the exporter uses.
    let pbr = world.get::<SurfacePbr>(primary).copied();
    let separate = geometry::collect_scene(world, save_registry, &animated_ids);
    Ok(FusedExportInput {
        path: path.to_path_buf(),
        extract_dir: extract_dir.map(Path::to_path_buf),
        max_texture_side,
        solids,
        materials,
        name,
        pbr,
        separate,
        piece_clips: piece_clips.to_vec(),
    })
}

fn snapshot_from_parts(
    input: FusedExportInput,
    fused: Option<CollectedScene>,
) -> Result<ExportSnapshot, String> {
    let mut entities = Vec::new();
    let mut warnings = Vec::new();
    let mut bounds_min = Vec3::splat(f32::INFINITY);
    let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
    let mut any = false;
    if let Some(fused) = fused {
        warnings.extend(fused.warnings);
        if !fused.entities.is_empty() {
            any = true;
            bounds_min = bounds_min.min(fused.bounds_min);
            bounds_max = bounds_max.max(fused.bounds_max);
            entities.extend(fused.entities);
        }
    }
    if !input.separate.entities.is_empty() {
        any = true;
        bounds_min = bounds_min.min(input.separate.bounds_min);
        bounds_max = bounds_max.max(input.separate.bounds_max);
    }
    warnings.extend(input.separate.warnings.clone());
    entities.extend(input.separate.entities);
    if !any || entities.is_empty() {
        return Err("no exportable geometry in the selection".to_string());
    }
    let export_pivot = Vec3::new(
        (bounds_min.x + bounds_max.x) * 0.5,
        bounds_min.y,
        (bounds_min.z + bounds_max.z) * 0.5,
    );
    Ok(ExportSnapshot {
        path: input.path,
        extract_dir: input.extract_dir,
        max_texture_side: input.max_texture_side,
        warnings,
        entities,
        pivot: export_pivot.to_array(),
        piece_clips: input.piece_clips,
    })
}

fn snapshot_from_union(
    input: FusedExportInput,
    union: Option<Union>,
) -> Result<ExportSnapshot, String> {
    let fused = match union {
        Some(Union { mesh, pivot }) => {
            let scene = geometry::collect_virtual_merged_scene(
                input.name.clone(),
                &mesh,
                pivot.as_vec3(),
                input.pbr,
            );
            Some(scene)
        }
        None => None,
    };
    snapshot_from_parts(input, fused)
}

#[cfg(test)]
pub(crate) fn export_world_glb_fused(
    world: &World,
    save_registry: &EntitySaveRegistry,
    entity_ids: &[EntityId],
    path: &Path,
    extract_dir: Option<&Path>,
    max_texture_side: Option<u32>,
) -> Result<super::ExportReport, String> {
    let input = prepare_fused_world_export(
        world,
        save_registry,
        entity_ids,
        path,
        extract_dir,
        max_texture_side,
    )?;
    let cancel = Arc::new(AtomicBool::new(false));
    let union = if input.solids.is_empty() {
        None
    } else {
        Some(union_solids_with_progress(
            &input.solids,
            &input.materials,
            &cancel,
            |_, _| {},
        )?)
    };
    let snapshot = snapshot_from_union(input, union)?;
    super::execute_export(snapshot, cancel)
}

impl State {
    /// Exports the selection as one fused mesh built only in memory. The union
    /// and GLB encoding run on the export worker thread; the scene, undo stack,
    /// dirty state, saves and entity ids are never touched.
    pub(crate) fn start_export_glb_fused(
        &mut self,
        entity_ids: &[EntityId],
        path: &str,
        max_texture_side: Option<u32>,
    ) {
        if self.glb_export.is_busy() {
            emit_glb_export(
                path,
                Err("another .glb export is already running".to_string()),
            );
            return;
        }
        let mut unique: Vec<EntityId> = Vec::new();
        for &id in entity_ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        if unique.len() < 2 {
            emit_glb_export(
                path,
                Err("Select at least two entities to export fused".to_string()),
            );
            return;
        }
        if let Some((id, reason)) = unique
            .iter()
            .find_map(|&id| self.fuse_blocker(id).map(|reason| (id, reason)))
        {
            emit_glb_export(path, Err(export_fused_blocked_message(id, reason)));
            return;
        }
        let extract_dir = rai_engine_core::startup_config::extract_dir().map(PathBuf::from);
        let input = match prepare_fused_world_export_with_clips(
            &self.world,
            &self.save_registry,
            &unique,
            Path::new(path.trim()),
            extract_dir.as_deref(),
            max_texture_side,
            &self.piece_clips,
        ) {
            Ok(input) => input,
            Err(error) => {
                emit_glb_export(path, Err(error));
                return;
            }
        };
        let event_path = path.to_string();
        let initial_total = input.solids.len().max(1) as u32;
        let task_id = next_task_id(KIND_EXPORT_GLB);
        emit_running(&task_id, KIND_EXPORT_GLB, 0, initial_total, None);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let worker_task_id = task_id.clone();
        let spawned = std::thread::Builder::new()
            .name("glb-export-fused".to_string())
            .spawn(move || {
                let mut progress =
                    TaskProgress::new(worker_task_id.clone(), KIND_EXPORT_GLB, initial_total);
                let mut done = 0u32;
                let mut total = initial_total;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let union = if input.solids.is_empty() {
                        None
                    } else {
                        Some(union_solids_with_progress(
                            &input.solids,
                            &input.materials,
                            &cancel_worker,
                            |union_done, _| {
                                done = union_done;
                                progress.report(union_done);
                            },
                        )?)
                    };
                    if cancel_worker.load(Ordering::Relaxed) {
                        return Err("export cancelled".to_string());
                    }
                    let snapshot = snapshot_from_union(input, union)?;
                    total = export_progress_total(&snapshot.entities);
                    progress.set_total(total);
                    done = 0;
                    execute_export_with_progress(
                        snapshot,
                        Arc::clone(&cancel_worker),
                        |current, _| {
                            done = current;
                            progress.report(current);
                        },
                    )
                }))
                .unwrap_or_else(|_| Err("GLB export failed unexpectedly".to_string()));
                match &result {
                    Ok(_) => emit_done(&worker_task_id, KIND_EXPORT_GLB, done, total),
                    Err(error) => {
                        emit_failed(&worker_task_id, KIND_EXPORT_GLB, done, total, error.clone())
                    }
                }
                emit_glb_export(&event_path, result);
            });
        match spawned {
            Ok(handle) => self.glb_export.start(handle, cancel),
            Err(error) => {
                let message = format!("cannot start export thread: {error}");
                emit_failed(&task_id, KIND_EXPORT_GLB, 0, initial_total, message.clone());
                emit_glb_export(path, Err(message));
            }
        }
    }
}
