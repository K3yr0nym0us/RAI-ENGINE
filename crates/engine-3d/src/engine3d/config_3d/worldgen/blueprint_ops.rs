//! Blueprint registry listing and group edits (`update_blueprint`).
//!
//! Worldgen scatter blueprints live in `State.blueprint_registry` and are
//! edited from the editor's blueprint manager: changes must reach the registry,
//! queued scatter jobs, scatter rules and the already-spawned entities.

use glam::{Quat, Vec3};

use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::ScriptSourceRecord;
use crate::engine3d::ipc::{
    BlueprintPlacementMeta, EngineBlueprintEntry, EngineEvent, SaveScriptSnapshot, send_event,
};

/// Fields changed by an `update_blueprint` command; `None` leaves the value.
pub(crate) struct BlueprintPatch {
    pub blueprint_id: String,
    pub name: Option<String>,
    pub category: Option<String>,
    pub colision: Option<bool>,
    pub physics_enabled: Option<bool>,
    pub physics_type: Option<String>,
    pub scale: Option<[f32; 3]>,
    pub rotation: Option<[f32; 4]>,
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    pub ground_blend: Option<f32>,
}

fn registry_entry(id: &str, meta: &BlueprintPlacementMeta) -> EngineBlueprintEntry {
    EngineBlueprintEntry {
        id: id.to_string(),
        name: meta.template_name.clone(),
        model: meta.model.clone(),
        category: meta.category.clone(),
        colision: meta.colision,
        physics_enabled: meta.physics_enabled,
        physics_type: meta.physics_type.clone(),
        scale: meta.scale,
        rotation: meta.rotation,
        scripts: meta.scripts.clone(),
        animations: meta.animations.clone(),
        ground_blend: meta.ground_blend,
        worldgen: id.starts_with("worldgen:"),
    }
}

fn valid_quat(rotation: [f32; 4]) -> Option<Quat> {
    if rotation.iter().all(|value| value.is_finite()) {
        Some(Quat::from_xyzw(
            rotation[0], rotation[1], rotation[2], rotation[3],
        ))
    } else {
        None
    }
}

fn valid_scale(scale: [f32; 3]) -> Option<Vec3> {
    if scale.iter().all(|value| value.is_finite()) {
        Some(Vec3::from_array(scale))
    } else {
        None
    }
}

impl State {
    /// Sends the current engine blueprint registry to the editor.
    pub(crate) fn send_blueprints_list(&self) {
        let mut blueprints: Vec<EngineBlueprintEntry> = self
            .blueprint_registry
            .iter()
            .map(|(id, meta)| {
                let mut entry = registry_entry(id, meta);
                if entry.ground_blend.is_none() {
                    entry.ground_blend = self
                        .worldgen
                        .scatter_rules
                        .iter()
                        .find(|(rule_id, _)| rule_id == id)
                        .and_then(|(_, rules)| {
                            serde_json::from_str::<serde_json::Value>(rules).ok()
                        })
                        .and_then(|rules| {
                            rules.get("groundBlend")?.as_f64().map(|height| height as f32)
                        })
                        .map(super::ground_blend::clamp_blend_height);
                }
                entry
            })
            .collect();
        blueprints.sort_by(|a, b| a.id.cmp(&b.id));
        send_event(&EngineEvent::EngineBlueprints { blueprints });
    }

    /// Removes the worldgen scatter blueprints after clearing/unloading the
    /// world so the editor list reflects what is registered.
    pub(crate) fn clear_worldgen_blueprints(&mut self) {
        let before = self.blueprint_registry.len();
        self.blueprint_registry
            .retain(|id, _| !id.starts_with("worldgen:"));
        if self.blueprint_registry.len() != before {
            self.send_blueprints_list();
        }
    }

    /// Applies a group edit to the registry, queued scatter jobs, scatter rules
    /// and the instances already spawned from the blueprint.
    pub(crate) fn update_blueprint(&mut self, patch: BlueprintPatch) {
        let blueprint_id = patch.blueprint_id;
        let matches = |id: &str| super::ground_blend::matches_blueprint(id, &blueprint_id);
        let physics_patch = patch.colision.is_some()
            || patch.physics_enabled.is_some()
            || patch.physics_type.is_some();
        let mut effective_physics = None;

        for (id, meta) in &mut self.blueprint_registry {
            if !matches(id) {
                continue;
            }
            if let Some(name) = &patch.name {
                meta.template_name = Some(name.clone());
            }
            if let Some(category) = &patch.category {
                meta.category = Some(category.clone());
            }
            if patch.colision.is_some() || patch.physics_enabled.is_some() {
                let enabled = patch
                    .physics_enabled
                    .or(patch.colision)
                    .unwrap_or(false);
                meta.colision = Some(enabled);
                meta.physics_enabled = Some(enabled);
            }
            if let Some(body_type) = &patch.physics_type {
                meta.physics_type = Some(body_type.clone());
            }
            if physics_patch {
                let enabled = meta
                    .physics_enabled
                    .or(meta.colision)
                    .unwrap_or(false);
                let body_type = meta
                    .physics_type
                    .clone()
                    .unwrap_or_else(|| "static".to_string());
                effective_physics = Some((enabled, body_type));
            }
            if let Some(scale) = patch.scale {
                meta.scale = Some(scale);
            }
            if let Some(rotation) = patch.rotation {
                meta.rotation = Some(rotation);
            }
            if let Some(scripts) = &patch.scripts {
                meta.scripts = Some(scripts.clone());
            }
            if let Some(height) = patch.ground_blend {
                meta.ground_blend = Some(height);
            }
        }

        let entities: Vec<EntityId> = self
            .entity_blueprint_ids
            .iter()
            .filter(|(_, blueprint)| matches(blueprint))
            .map(|(&id, _)| id)
            .collect();

        if patch.scale.is_some() || patch.rotation.is_some() {
            let scale = patch.scale.and_then(valid_scale);
            let rotation = patch.rotation.and_then(valid_quat);
            for &id in &entities {
                if let Some(transform) = self.world.get_mut::<Transform>(id) {
                    if let Some(scale) = scale {
                        transform.scale = scale;
                    }
                    if let Some(rotation) = rotation {
                        transform.rotation = rotation;
                    }
                }
                self.sync_entity_physics_collider(id);
            }
            for job in &mut self.worldgen.scatter_jobs {
                if matches(&job.blueprint_id) {
                    for pose in &mut job.remaining {
                        if let Some(scale) = patch.scale {
                            pose.scale = scale;
                        }
                        if let Some(rotation) = patch.rotation {
                            pose.rotation = rotation;
                        }
                    }
                }
            }
            for placement in &mut self.worldgen.placements {
                if matches(&placement.blueprint_id) {
                    if let Some(scale) = patch.scale {
                        placement.scale = scale;
                    }
                    if let Some(rotation) = patch.rotation {
                        placement.rotation = rotation;
                    }
                }
            }
        }

        if let Some(name) = &patch.name {
            for job in &mut self.worldgen.scatter_jobs {
                if matches(&job.blueprint_id) {
                    job.display = name.clone();
                }
            }
        }
        if let Some(category) = &patch.category {
            for job in &mut self.worldgen.scatter_jobs {
                if matches(&job.blueprint_id) {
                    job.category = Some(category.clone());
                }
            }
        }

        if physics_patch {
            let (enabled, body_type) = effective_physics.unwrap_or_else(|| {
                (
                    patch
                        .physics_enabled
                        .or(patch.colision)
                        .unwrap_or(false),
                    patch
                        .physics_type
                        .clone()
                        .unwrap_or_else(|| "static".to_string()),
                )
            });
            for &id in &entities {
                self.entity_colision.insert(id, enabled);
                if enabled {
                    if self.play_character_entity == Some(id)
                        || self.editor_camera_entity == Some(id)
                    {
                        self.physics.remove_entity_body(id);
                    } else {
                        self.set_entity_physics_from_mesh_aabb(id, &body_type);
                    }
                } else if self.play_character_entity != Some(id) {
                    self.physics.remove_entity_body(id);
                }
                send_event(&EngineEvent::PhysicsChanged {
                    entity_id: id,
                    enabled,
                    body_type: body_type.clone(),
                });
            }
            for job in &mut self.worldgen.scatter_jobs {
                if matches(&job.blueprint_id) {
                    job.physics_enabled = enabled;
                    job.physics_type = body_type.clone();
                }
            }
            for (id, rules) in &mut self.worldgen.scatter_rules {
                if matches(id)
                    && let Ok(mut value) = serde_json::from_str::<serde_json::Value>(rules)
                    && let Some(object) = value.as_object_mut()
                {
                    // A static collider is the scatter "With collision" rule;
                    // other body types come from the registry metadata.
                    if body_type == "static" {
                        object.insert("collision".to_string(), enabled.into());
                    } else {
                        object.remove("collision");
                    }
                    *rules = value.to_string();
                }
            }
        }

        if let Some(scripts) = &patch.scripts {
            for &id in &entities {
                self.script_engine.detach_entity(id);
                self.save_registry.script_sources.remove(&id);
                for script in scripts {
                    if let Err(error) =
                        self.script_engine
                            .attach_script(id, &script.id, &script.source)
                    {
                        send_event(&EngineEvent::Error {
                            message: format!("Error en script '{}': {error}", script.id),
                        });
                        continue;
                    }
                    self.save_registry
                        .script_sources
                        .entry(id)
                        .or_default()
                        .push(ScriptSourceRecord {
                            id: script.id.clone(),
                            name: script.name.clone(),
                            source: script.source.clone(),
                        });
                }
            }
        }

        if let Some(height) = patch.ground_blend {
            self.set_blueprint_ground_blend(&blueprint_id, height);
        }

        self.send_blueprints_list();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_entry_maps_worldgen_blueprint_fields() {
        let meta: BlueprintPlacementMeta = serde_json::from_value(serde_json::json!({
            "blueprint_id": "worldgen:biome:forest:fir_tree_01:0",
            "model": "C:/models/fir_tree_01.glb",
            "template_name": "Fir Tree",
            "category": "environment",
            "colision": true,
            "physics_type": "static",
            "scale": [1.0, 2.0, 1.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "ground_blend": 0.25
        }))
        .expect("meta");
        let entry = registry_entry("worldgen:biome:forest:fir_tree_01:0", &meta);
        assert_eq!(entry.name.as_deref(), Some("Fir Tree"));
        assert_eq!(entry.model.as_deref(), Some("C:/models/fir_tree_01.glb"));
        assert_eq!(entry.colision, Some(true));
        assert_eq!(entry.ground_blend, Some(0.25));
        assert!(entry.worldgen);
        let value = serde_json::to_value(&entry).expect("json");
        assert_eq!(value["id"], "worldgen:biome:forest:fir_tree_01:0");
        assert_eq!(value["worldgen"], true);
    }

    #[test]
    fn project_blueprints_are_not_marked_worldgen() {
        let meta: BlueprintPlacementMeta = serde_json::from_value(serde_json::json!({
            "blueprint_id": "bp_house",
            "template_name": "House"
        }))
        .expect("meta");
        let entry = registry_entry("bp_house", &meta);
        assert!(!entry.worldgen);
    }
}
