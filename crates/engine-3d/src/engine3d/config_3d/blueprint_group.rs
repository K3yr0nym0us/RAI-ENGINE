//! Group blueprints: several entities captured with their relative layout,
//! visual, physics, scripts and interaction state, instantiated together.
//!
//! Each instance gets independent ECS entities and components (so tooltip
//! scripts and interaction state never leak between instances), while GPU
//! geometry of the parts is shared through the blueprint part cache.

use glam::{Mat4, Quat, Vec3};

use crate::engine3d::config_3d::blueprint_geometry::sized;
use crate::engine3d::config_3d::placement_ghost::shape_local_bounds;
use crate::engine3d::config_3d::quick_build::{
    GHOST_OFFSCREEN, QuickBuildBlueprint, apply_blueprint_instance_metadata,
    resolve_quick_build_entity_category,
};
use crate::engine3d::config_3d::static_model_cache::StaticModelCacheOutcome;
use crate::engine3d::ecs::{
    EntityId, MeshComponent, NonSelectable, StaticModelPart, StaticModelParts, Transform,
};
use crate::engine3d::engine::entity_restore::{
    apply_entity_animations_snapshots, apply_entity_scripts_snapshots,
};
use crate::engine3d::engine::{State, UndoAction};
use crate::engine3d::ipc::{
    BlueprintPartMeta, BoxShapeSnapshot, EngineCommand, EngineCommand3dOnly, EngineCommandCommon,
    EngineEvent, send_event,
};
use crate::engine3d::merge::SharedMergedMesh;
use crate::engine3d::merge::spawn::MergedSpawn;
use crate::engine3d::mesh::BoxShapeKind;
use rai_engine_core::editor_defaults::entity_label_for_category;
use serde::Serialize;

/// GPU assets of one group blueprint part, shared by every instance.
#[derive(Clone)]
pub enum BlueprintPartAssets {
    BoxShape { mesh_idx: usize, tex_idx: usize },
    Merged(Vec<StaticModelPart>),
}

/// Result of capturing a group of entities into a blueprint.
#[derive(Serialize)]
pub struct BlueprintGroupCapture {
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub parts: Vec<BlueprintPartMeta>,
}

fn normalize_quat(quat: Quat) -> Quat {
    if quat.length_squared() < 1e-12 || !quat.is_finite() {
        Quat::IDENTITY
    } else {
        quat.normalize()
    }
}

fn quat_from_array(value: [f32; 4]) -> Quat {
    normalize_quat(Quat::from_xyzw(value[0], value[1], value[2], value[3]))
}

fn quat_to_array(quat: Quat) -> [f32; 4] {
    [quat.x, quat.y, quat.z, quat.w]
}

fn sanitize_scale(scale: [f32; 3]) -> [f32; 3] {
    scale.map(|value| {
        if value.is_finite() && value.abs() >= 1e-4 {
            value
        } else {
            1.0
        }
    })
}

fn part_model_path(part: &BlueprintPartMeta) -> Option<String> {
    part.model_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            part.model
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
}

fn is_geometry_part(part: &BlueprintPartMeta) -> bool {
    part.box_shape.is_some() || part.merged_mesh.is_some()
}

/// The model path of a group part, rejecting placeholder markers.
fn model_path_for_part(part: &BlueprintPartMeta) -> Result<String, String> {
    let path = part_model_path(part)
        .ok_or_else(|| "blueprint part has neither geometry nor a model".to_string())?;
    if path.starts_with('[') {
        return Err(format!(
            "blueprint part has marker '{path}' without its geometry"
        ));
    }
    Ok(path)
}

fn part_cache_key(blueprint_id: &str, index: usize) -> (String, u32) {
    (blueprint_id.to_string(), index as u32)
}

impl State {
    /// Captures `ids` (the first one is the root) into a group blueprint.
    pub fn capture_blueprint_group(
        &self,
        ids: &[EntityId],
    ) -> Result<BlueprintGroupCapture, String> {
        let mut unique: Vec<EntityId> = Vec::new();
        for &id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        if unique.is_empty() {
            return Err("select at least one entity".to_string());
        }
        let root_id = unique[0];
        let root_t = self
            .world
            .get::<Transform>(root_id)
            .cloned()
            .ok_or_else(|| format!("entity {root_id} no longer exists"))?;
        let root_rotation = normalize_quat(root_t.rotation);
        let root_scale = sanitize_scale(root_t.scale.to_array());
        let root_matrix = Mat4::from_scale_rotation_translation(
            Vec3::from_array(root_scale),
            root_rotation,
            root_t.position,
        );
        let root_inv = root_matrix.inverse();

        let mut parts = Vec::with_capacity(unique.len());
        for &id in &unique {
            let transform = self
                .world
                .get::<Transform>(id)
                .cloned()
                .ok_or_else(|| format!("entity {id} no longer exists"))?;
            let meta = self
                .resolve_entity_save_meta(id)
                .or_else(|| self.save_registry.meta.get(&id).cloned())
                .ok_or_else(|| format!("entity {id} has no save metadata"))?;
            let snapshot = crate::engine3d::save_entity_3d::build_entity_3d_snapshot(
                self, id, &meta, &transform,
            );
            let local = root_inv
                * Mat4::from_scale_rotation_translation(
                    transform.scale,
                    transform.rotation,
                    transform.position,
                );
            let (local_scale, local_rotation, local_position) =
                local.to_scale_rotation_translation();
            let local_position = local_position
                .to_array()
                .map(|value| if value.is_finite() { value } else { 0.0 });
            let local_scale = local_scale.to_array().map(|value| {
                if value.is_finite() && value.abs() >= 1e-6 {
                    value
                } else {
                    1.0
                }
            });
            let root_motion = self
                .root_motion_by_clip
                .get(&id)
                .map(|by_clip| {
                    let mut names: Vec<String> = by_clip
                        .iter()
                        .filter(|(_, enabled)| **enabled)
                        .map(|(name, _)| name.clone())
                        .collect();
                    names.sort();
                    names
                })
                .filter(|names| !names.is_empty());
            parts.push(BlueprintPartMeta {
                name: Some(snapshot.name.clone()),
                kind: Some(meta.kind.clone()),
                category: Some(snapshot.category.clone()),
                model: Some(snapshot.model.clone()),
                model_id: snapshot.model_id.clone(),
                local_position,
                local_rotation: quat_to_array(normalize_quat(local_rotation)),
                local_scale,
                box_shape: snapshot.box_shape.clone(),
                merged_mesh: snapshot.merged_mesh.clone(),
                colision: Some(snapshot.colision),
                physics_enabled: Some(snapshot.physics_type.is_some()),
                physics_type: snapshot.physics_type.clone(),
                scripts: snapshot.scripts.clone(),
                animations: snapshot.animations.clone(),
                default_animation: self.model_clip_defaults.get(&id).cloned(),
                root_motion_animations: root_motion,
                retarget_clips: snapshot.retarget_clips.clone(),
                control_bindings: self.control_bindings_by_entity.get(&id).cloned(),
                interactable: snapshot.interactable.clone(),
                ground_blend: snapshot.ground_blend,
            });
        }
        Ok(BlueprintGroupCapture {
            rotation: quat_to_array(root_rotation),
            scale: root_scale,
            parts,
        })
    }

    /// Instantiates a blueprint (single or group) at `position` without
    /// activating the quick build tool.
    pub fn place_blueprint_instance(
        &mut self,
        bp: &QuickBuildBlueprint,
        position: [f32; 3],
        rotation: Option<[f32; 4]>,
        scale: Option<[f32; 3]>,
    ) -> Result<Vec<EntityId>, String> {
        let rotation = rotation
            .map(quat_from_array)
            .unwrap_or_else(|| quat_from_array(bp.rotation));
        let scale = sanitize_scale(scale.unwrap_or_else(|| bp.scale.unwrap_or([1.0; 3])));
        if !bp.parts.is_empty() {
            return self.place_blueprint_group(bp, position, rotation, scale, true);
        }
        if let Some(geometry) = bp.geometry.clone() {
            let mut effective = bp.clone();
            effective.rotation = quat_to_array(rotation);
            effective.scale = Some(scale);
            effective.geometry = Some(geometry);
            return self
                .place_geometry_blueprint(&effective, position, scale)
                .map(|id| vec![id])
                .ok_or_else(|| "could not place the blueprint".to_string());
        }
        let category = resolve_quick_build_entity_category(bp);
        let is_environment = category.as_deref() == Some("environment");
        let physics_enabled = if is_environment {
            true
        } else {
            bp.physics_enabled
        };
        let physics_type = if is_environment {
            "static"
        } else {
            bp.physics_type.as_str()
        };
        let label = entity_label_for_category(category.as_deref());
        let name = self.next_numbered_entity_name(label);
        let path = bp
            .model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "blueprint has neither geometry nor a model".to_string())?;
        let id = self.spawn_cached_model_from_save(
            path,
            position,
            quat_to_array(rotation),
            scale,
            Some(&name),
            category.clone(),
            bp.blueprint_id.clone(),
            physics_enabled,
            physics_type,
            None,
            true,
        )?;
        apply_blueprint_instance_metadata(self, id, bp);
        send_event(&EngineEvent::EntityCreated {
            id,
            blueprint_id: bp.blueprint_id.clone(),
            blueprint_part: None,
        });
        Ok(vec![id])
    }

    /// Instantiates every part of a group blueprint with its own components.
    pub(crate) fn place_blueprint_group(
        &mut self,
        bp: &QuickBuildBlueprint,
        position: [f32; 3],
        root_rotation: Quat,
        root_scale: [f32; 3],
        track_undo: bool,
    ) -> Result<Vec<EntityId>, String> {
        let parts = bp.parts.clone();
        if parts.is_empty() {
            return Err("group blueprint has no parts".to_string());
        }
        // Validate everything before creating the first entity.
        for part in &parts {
            if let Some(mesh) = &part.merged_mesh {
                mesh.validate()?;
            }
            if !is_geometry_part(part) {
                let path = model_path_for_part(part)?;
                match self.try_ensure_static_model_cached(&path) {
                    Ok(StaticModelCacheOutcome::Ready) => {}
                    Ok(StaticModelCacheOutcome::Pending) => {
                        return Err(format!("model '{path}' is still loading; try again"));
                    }
                    Err(error) => return Err(error),
                }
                if self
                    .cached_static_model_parts(&path)
                    .is_none_or(|cached| cached.is_empty())
                {
                    return Err(format!("empty model: {path}"));
                }
            }
        }

        let root_rotation = normalize_quat(root_rotation);
        let root_scale = sanitize_scale(root_scale);
        let root_matrix = Mat4::from_scale_rotation_translation(
            Vec3::from_array(root_scale),
            root_rotation,
            Vec3::from_array(position),
        );
        let blueprint_id = bp.blueprint_id.clone();
        let cache_blueprint_id = blueprint_id.clone().unwrap_or_default();
        let mut created = Vec::with_capacity(parts.len());
        let mut undo_actions = Vec::with_capacity(parts.len());

        for (index, part) in parts.iter().enumerate() {
            let local_matrix = Mat4::from_scale_rotation_translation(
                Vec3::from_array(part.local_scale),
                quat_from_array(part.local_rotation),
                Vec3::from_array(part.local_position),
            );
            let (world_scale, world_rotation, world_position) =
                (root_matrix * local_matrix).to_scale_rotation_translation();
            let world_rotation = normalize_quat(world_rotation);
            let category = part
                .category
                .clone()
                .or_else(|| blueprint_id.as_deref().map(|_| "object".to_string()));
            let label = part
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| entity_label_for_category(category.as_deref()))
                .to_string();
            let name = self.next_numbered_entity_name(&label);
            let colision = part.colision.unwrap_or(true);
            let geometry_part = is_geometry_part(part);
            let id = if let Some(shape) = part.box_shape.as_ref() {
                let assets = self.blueprint_box_assets(&cache_blueprint_id, index, shape);
                let mut shape = sized(shape.clone(), world_scale.to_array());
                shape.collision = colision;
                let id = self.spawn_cached_box_shape(
                    &name,
                    world_position.to_array(),
                    quat_to_array(world_rotation),
                    shape,
                    category.clone(),
                    assets,
                );
                // The group owns a single undo step.
                self.undo_stack.pop();
                id
            } else if let Some(mesh) = part.merged_mesh.as_ref() {
                let parts = self.blueprint_merged_assets(&cache_blueprint_id, index, mesh);
                let id = self
                    .spawn_merged_entity_with_parts(
                        MergedSpawn {
                            id: None,
                            name,
                            position: world_position.to_array(),
                            rotation: quat_to_array(world_rotation),
                            scale: world_scale.to_array(),
                            mesh: mesh.clone(),
                            colision,
                            category: category.clone(),
                        },
                        parts,
                    )
                    .map_err(|message| {
                        send_event(&EngineEvent::Error {
                            message: message.clone(),
                        });
                        message
                    })?;
                self.register_entity_blueprint_id(id, blueprint_id.clone().unwrap_or_default());
                id
            } else {
                let path = model_path_for_part(part)?;
                let is_environment = category.as_deref() == Some("environment");
                let physics_enabled = if is_environment {
                    true
                } else {
                    part.physics_enabled.unwrap_or(false)
                };
                let physics_type = if is_environment {
                    "static".to_string()
                } else {
                    part.physics_type
                        .clone()
                        .unwrap_or_else(|| "static".to_string())
                };
                let id = self
                    .spawn_cached_model_from_save(
                        &path,
                        world_position.to_array(),
                        quat_to_array(world_rotation),
                        world_scale.to_array(),
                        Some(&name),
                        category.clone(),
                        blueprint_id.clone(),
                        physics_enabled,
                        &physics_type,
                        None,
                        false,
                    )
                    .map_err(|message| {
                        for &spawned in &created {
                            self.handle_command(EngineCommand::Common(
                                EngineCommandCommon::RemoveEntity { id: spawned },
                            ));
                        }
                        message
                    })?;
                id
            };
            if blueprint_id.is_some() && !geometry_part {
                // Already registered by the model spawn path; figure/merged need it.
                if let Some(bp_id) = blueprint_id.as_ref()
                    && self.entity_blueprint_ids.get(&id) != Some(bp_id)
                {
                    self.register_entity_blueprint_id(id, bp_id.clone());
                }
            } else if let Some(bp_id) = blueprint_id.as_ref() {
                self.register_entity_blueprint_id(id, bp_id.clone());
            }
            self.apply_blueprint_part_metadata(id, part, geometry_part);
            created.push(id);
            if track_undo && let Some(snapshot) = self.capture_entity_undo_snapshot(id) {
                undo_actions.push(UndoAction::RemoveEntity { snapshot });
            }
            send_event(&EngineEvent::EntityCreated {
                id,
                blueprint_id: blueprint_id.clone(),
                blueprint_part: Some(index as u32),
            });
        }
        if track_undo {
            self.push_group_undo(undo_actions);
        }
        Ok(created)
    }

    fn apply_blueprint_part_metadata(
        &mut self,
        id: EntityId,
        part: &BlueprintPartMeta,
        geometry_part: bool,
    ) {
        if let Some(category) = part.category.clone()
            && let Some(meta) = self.save_registry.meta.get_mut(&id)
        {
            meta.entity_category = Some(category);
        }
        self.entity_colision
            .insert(id, part.colision.unwrap_or(true));
        apply_entity_scripts_snapshots(self, id, part.scripts.as_deref());
        apply_entity_animations_snapshots(self, id, part.animations.as_deref());
        if let Some(name) = part.default_animation.as_deref() {
            self.handle_command(EngineCommand::Common(
                EngineCommandCommon::SetDefaultAnimation {
                    id,
                    animation_id: name.to_string(),
                },
            ));
        }
        for name in part.root_motion_animations.iter().flatten() {
            self.handle_command(EngineCommand::Only3d(
                EngineCommand3dOnly::SetAnimationRootMotion {
                    id,
                    animation_id: name.clone(),
                    enabled: true,
                },
            ));
        }
        self.apply_retarget_source_from_restore(id, &part.retarget_clips);
        if let Some(bindings) = part.control_bindings.clone() {
            self.handle_command(EngineCommand::Common(
                EngineCommandCommon::SetControlBindings { id, bindings },
            ));
        }
        if let Some(interactable) = part.interactable.clone() {
            self.world.insert(id, interactable);
        }
        if let Some(height) = part.ground_blend {
            self.set_entity_ground_blend(id, height);
        }
        if !geometry_part
            && (part.colision.unwrap_or(true) || part.physics_enabled.unwrap_or(false))
        {
            self.reconcile_entity_physics_with_mesh(id);
        }
    }

    fn blueprint_box_assets(
        &mut self,
        blueprint_id: &str,
        index: usize,
        shape: &BoxShapeSnapshot,
    ) -> (usize, usize) {
        let key = part_cache_key(blueprint_id, index);
        if let Some(BlueprintPartAssets::BoxShape { mesh_idx, tex_idx }) =
            self.blueprint_part_assets.get(&key).cloned()
        {
            return (mesh_idx, tex_idx);
        }
        let mut resolved = shape.clone();
        self.resolve_box_shape_texture(&mut resolved);
        let (mesh_idx, tex_idx) = self.ensure_box_shape_gpu_assets(&resolved);
        self.blueprint_part_assets
            .insert(key, BlueprintPartAssets::BoxShape { mesh_idx, tex_idx });
        (mesh_idx, tex_idx)
    }

    fn blueprint_merged_assets(
        &mut self,
        blueprint_id: &str,
        index: usize,
        mesh: &SharedMergedMesh,
    ) -> Vec<StaticModelPart> {
        let key = part_cache_key(blueprint_id, index);
        if let Some(BlueprintPartAssets::Merged(parts)) =
            self.blueprint_part_assets.get(&key).cloned()
        {
            return parts;
        }
        let parts = self.upload_merged_mesh(mesh);
        self.blueprint_part_assets
            .insert(key, BlueprintPartAssets::Merged(parts.clone()));
        parts
    }

    /// Local bounds of every part in the group root space, for ghost placement.
    pub(crate) fn group_local_bounds(
        &self,
        bp: &QuickBuildBlueprint,
    ) -> Option<([f32; 3], [f32; 3])> {
        let mut min = Vec3::MAX;
        let mut max = Vec3::MIN;
        let mut any = false;
        for part in &bp.parts {
            let bounds = if let Some(shape) = &part.box_shape {
                shape_local_bounds(BoxShapeKind::parse(&shape.shape))
            } else if let Some(mesh) = &part.merged_mesh {
                let (lo, hi) = mesh.bounds();
                (lo.to_array(), hi.to_array())
            } else if let Some(path) = part_model_path(part) {
                self.cached_model_bounds(&path)
                    .unwrap_or(([-0.5; 3], [0.5; 3]))
            } else {
                continue;
            };
            let local = Mat4::from_scale_rotation_translation(
                Vec3::from_array(part.local_scale),
                quat_from_array(part.local_rotation),
                Vec3::from_array(part.local_position),
            );
            let (lo, hi) = (Vec3::from_array(bounds.0), Vec3::from_array(bounds.1));
            for x in [lo.x, hi.x] {
                for y in [lo.y, hi.y] {
                    for z in [lo.z, hi.z] {
                        let point = local.transform_point3(Vec3::new(x, y, z));
                        min = min.min(point);
                        max = max.max(point);
                        any = true;
                    }
                }
            }
        }
        any.then_some((min.to_array(), max.to_array()))
    }

    pub(crate) fn is_quick_build_ghost(&self, id: EntityId) -> bool {
        self.quick_build_ghost_id == Some(id)
            || self
                .quick_build_group_ghosts
                .iter()
                .any(|(_, ghost)| *ghost == id)
    }

    pub(crate) fn clear_quick_build_ghosts(&mut self) {
        if let Some(id) = self.quick_build_ghost_id.take() {
            self.world.despawn(id);
        }
        for (_, id) in self.quick_build_group_ghosts.drain(..) {
            self.world.despawn(id);
        }
    }

    /// Creates the missing ghost entities of the active group blueprint.
    pub(crate) fn spawn_missing_group_ghosts(&mut self, bp: &QuickBuildBlueprint) {
        let blueprint_id = bp.blueprint_id.clone().unwrap_or_default();
        let parts = bp.parts.clone();
        for (index, part) in parts.iter().enumerate() {
            if self
                .quick_build_group_ghosts
                .iter()
                .any(|(existing, _)| *existing == index)
            {
                continue;
            }
            if let Some(ghost) = self.spawn_group_ghost_part(&blueprint_id, index, part) {
                self.quick_build_group_ghosts.push((index, ghost));
            }
        }
    }

    fn spawn_group_ghost_part(
        &mut self,
        blueprint_id: &str,
        index: usize,
        part: &BlueprintPartMeta,
    ) -> Option<EntityId> {
        let mut ghost_parts: Option<Vec<StaticModelPart>> = None;
        let mesh_component = if let Some(shape) = part.box_shape.as_ref() {
            let assets = self.blueprint_box_assets(blueprint_id, index, shape);
            MeshComponent {
                mesh_idx: assets.0,
                tex_idx: assets.1,
            }
        } else if let Some(mesh) = part.merged_mesh.as_ref() {
            let parts = self.blueprint_merged_assets(blueprint_id, index, mesh);
            let first = *parts.first()?;
            ghost_parts = Some(parts);
            MeshComponent {
                mesh_idx: first.mesh_idx,
                tex_idx: first.tex_idx,
            }
        } else {
            let path = part_model_path(part)?;
            match self.try_ensure_static_model_cached(&path) {
                Ok(StaticModelCacheOutcome::Ready) => {}
                Ok(StaticModelCacheOutcome::Pending) => return None,
                Err(error) => {
                    log::warn!("[quick_build] no se pudo precargar fantasma de {path}: {error}");
                    return None;
                }
            }
            let cached = self.cached_static_model_parts(&path)?.to_vec();
            let first = *cached.first()?;
            let mut parts = Vec::with_capacity(cached.len());
            for part in &cached {
                parts.push(StaticModelPart {
                    mesh_idx: part.mesh_idx,
                    tex_idx: part.tex_idx,
                    mr_tex_idx: part.mr_tex_idx,
                    ao_tex_idx: part.ao_tex_idx,
                    emissive_tex_idx: part.emissive_tex_idx,
                    normal_tex_idx: part.normal_tex_idx,
                    roughness: part.roughness,
                    metallic: part.metallic,
                    ior: part.ior,
                    base_color_factor: part.base_color_factor,
                    emissive_factor: part.emissive_factor,
                    normal_scale: part.normal_scale,
                    alpha_mode: part.alpha_mode,
                    alpha_cutoff: part.alpha_cutoff,
                });
            }
            ghost_parts = Some(parts);
            MeshComponent {
                mesh_idx: first.mesh_idx,
                tex_idx: first.tex_idx,
            }
        };
        let ghost = self.world.spawn(Some("__qb_ghost__"));
        self.world.insert(ghost, mesh_component);
        if let Some(parts) = ghost_parts {
            self.world.insert(ghost, StaticModelParts { parts });
        }
        self.world.insert(
            ghost,
            Transform {
                position: Vec3::splat(GHOST_OFFSCREEN),
                ..Default::default()
            },
        );
        self.world.insert(ghost, NonSelectable);
        Some(ghost)
    }

    /// Places every ghost of the active group at the root transform.
    pub(crate) fn sync_group_ghost_transforms(
        &mut self,
        position: [f32; 3],
        rotation: Quat,
        scale: [f32; 3],
    ) {
        let Some(bp) = self.quick_build_blueprint.clone() else {
            return;
        };
        if bp.parts.is_empty() {
            return;
        }
        let root = Mat4::from_scale_rotation_translation(
            Vec3::from_array(scale),
            normalize_quat(rotation),
            Vec3::from_array(position),
        );
        for &(index, ghost) in &self.quick_build_group_ghosts {
            let Some(part) = bp.parts.get(index) else {
                continue;
            };
            let local = Mat4::from_scale_rotation_translation(
                Vec3::from_array(part.local_scale),
                quat_from_array(part.local_rotation),
                Vec3::from_array(part.local_position),
            );
            let (part_scale, part_rotation, part_position) =
                (root * local).to_scale_rotation_translation();
            if let Some(transform) = self.world.get_mut::<Transform>(ghost) {
                transform.position = part_position;
                transform.rotation = normalize_quat(part_rotation);
                transform.scale = part_scale;
            }
        }
    }
}
