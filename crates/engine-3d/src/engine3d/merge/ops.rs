//! Fuse, copy, paste and delete of several entities, each one a single undo step.

use glam::{Quat, Vec3};
use std::sync::Arc;

use super::config::EntityConfig;
use super::data::SharedMergedMesh;
use super::sources::{figure_solid, merged_solid};
use super::spawn::MergedSpawn;
use super::union::union_solids;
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
    /// inherits name, scripts and configuration from the first one. On any
    /// failure the originals are left untouched.
    pub fn fuse_entities(&mut self, ids: &[EntityId]) {
        let mut unique: Vec<EntityId> = Vec::new();
        for &id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        if unique.len() < 2 {
            return error("Select at least two entities to merge");
        }
        if unique.iter().any(|&id| self.fuse_blocker(id).is_some()) {
            return error("Only figures and merged entities can be merged");
        }
        match self.build_fusion(&unique) {
            Ok(spawn) => {
                self.create_merge_backups(&unique);
                self.apply_fusion(&unique, spawn);
            }
            Err(message) => error(message),
        }
    }

    fn build_fusion(&self, ids: &[EntityId]) -> Result<MergedSpawn, String> {
        let mut materials = Vec::new();
        let mut solids = Vec::with_capacity(ids.len());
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
            if let Some(mesh) = &meta.merged_mesh {
                colision |= self.entity_colision.get(&id).copied().unwrap_or(true);
                solids.push(merged_solid(mesh, transform, &mut materials)?);
            } else if let Some(shape) = &meta.box_shape {
                colision |= shape.collision;
                solids.push(figure_solid(shape, transform, &mut materials)?);
            }
        }
        let union = union_solids(&solids, &materials)?;
        let primary = ids[0];
        Ok(MergedSpawn {
            id: None,
            name: self
                .world
                .get::<NameComponent>(primary)
                .map(|n| n.name.clone())
                .unwrap_or_else(|| format!("Entity {primary}")),
            position: union.pivot.as_vec3().to_array(),
            rotation: Quat::IDENTITY.to_array(),
            scale: [1.0; 3],
            mesh: Arc::new(union.mesh),
            colision,
            category: self
                .save_registry
                .meta
                .get(&primary)
                .and_then(|meta| meta.entity_category.clone()),
        })
    }

    fn apply_fusion(&mut self, ids: &[EntityId], spawn: MergedSpawn) {
        let primary = ids[0];
        let inherited = self.capture_entity_config(primary);
        let mut actions = self.remove_for_group(ids);
        let id = match self.spawn_merged_entity(spawn) {
            Ok(id) => id,
            Err(message) => {
                self.revert_group(actions);
                return error(message);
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
        if let Some(snapshot) = self.capture_entity_undo_snapshot(id) {
            actions.push(UndoAction::RemoveEntity { snapshot });
        }
        self.push_group_undo(actions);
        self.select_only(&[id]);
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
        let raw_name = self.world.get::<NameComponent>(id)?.name.clone();
        let name = super::backup::parse_merge_backup_name(&raw_name)
            .map(|backup| backup.original)
            .unwrap_or(raw_name);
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
        send_event(&EngineEvent::EntitiesCopied {
            ids: source_ids.clone(),
        });
        self.entity_clipboard = entries;
        for id in source_ids {
            self.touch_merge_backup(id);
        }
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
        // requested one (merge backups are collision-free).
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
        let source_ids: Vec<EntityId> = pairs.iter().map(|p| p[0]).collect();
        let ids: Vec<EntityId> = pairs.iter().map(|p| p[1]).collect();
        send_event(&EngineEvent::EntitiesPasted {
            pairs,
            from_clipboard: true,
        });
        self.push_group_undo(actions);
        self.select_only(&ids);
        for id in source_ids {
            self.touch_merge_backup(id);
        }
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
