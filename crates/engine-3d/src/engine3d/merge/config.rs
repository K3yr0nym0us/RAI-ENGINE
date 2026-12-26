//! Per-entity gameplay configuration kept outside the ECS. Undo and paste carry
//! it, because removing an entity clears these maps.

use crate::engine3d::config_3d::bone_physics::BonePhysicsSnapshot;
use crate::engine3d::config_3d::entity_sockets::EntitySocketSnapshot;
use crate::engine3d::config_3d::npc_ai::NpcAiConfig;
use crate::engine3d::config_3d::projectiles::ProjectileConfig;
use crate::engine3d::ecs::{EntityId, Interactable, SurfacePbr};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::ScriptSourceRecord;
use crate::engine3d::ipc::ControlBindingsData;

#[derive(Clone, Default)]
pub struct EntityConfig {
    pub colision: Option<bool>,
    hardness: Option<u32>,
    blueprint_id: Option<String>,
    is_npc: bool,
    npc_ai: Option<NpcAiConfig>,
    scripts: Vec<ScriptSourceRecord>,
    interactable: Option<Interactable>,
    pbr: Option<SurfacePbr>,
    controls: Option<ControlBindingsData>,
    sockets: Vec<EntitySocketSnapshot>,
    bone_physics: Vec<BonePhysicsSnapshot>,
    projectile: Option<ProjectileConfig>,
}

impl State {
    pub(crate) fn capture_entity_config(&self, id: EntityId) -> EntityConfig {
        EntityConfig {
            colision: self.entity_colision.get(&id).copied(),
            hardness: self.entity_hardness.get(&id).copied(),
            blueprint_id: self.entity_blueprint_ids.get(&id).cloned(),
            is_npc: self.entity_is_npc_for(id),
            npc_ai: self.entity_npc_ai_for(id),
            scripts: self
                .save_registry
                .script_sources
                .get(&id)
                .cloned()
                .unwrap_or_default(),
            interactable: self.world.get::<Interactable>(id).cloned(),
            pbr: self.world.get::<SurfacePbr>(id).copied(),
            controls: self.control_bindings_by_entity.get(&id).cloned(),
            sockets: self
                .entity_sockets
                .get(&id)
                .map(|list| list.iter().map(|s| s.to_snapshot()).collect())
                .unwrap_or_default(),
            bone_physics: self.list_entity_bone_physics(id),
            projectile: self.entity_projectile_config.get(&id).cloned(),
        }
    }

    pub(crate) fn apply_entity_config(&mut self, id: EntityId, config: &EntityConfig) {
        if let Some(colision) = config.colision {
            self.entity_colision.insert(id, colision);
        }
        if let Some(hardness) = config.hardness {
            self.entity_hardness.insert(id, hardness);
        }
        if let Some(blueprint_id) = &config.blueprint_id {
            self.register_entity_blueprint_id(id, blueprint_id.clone());
        }
        if config.is_npc {
            self.set_entity_npc(id, true);
        }
        if let Some(npc_ai) = config.npc_ai {
            self.set_npc_ai(id, npc_ai);
        }
        if !config.scripts.is_empty() {
            self.save_registry
                .script_sources
                .insert(id, config.scripts.clone());
            for script in &config.scripts {
                if let Err(message) =
                    self.script_engine
                        .attach_script(id, &script.name, &script.source)
                {
                    log::warn!("[entity] script '{}': {message}", script.name);
                }
            }
        }
        if let Some(interactable) = &config.interactable {
            self.world.insert(id, interactable.clone());
        }
        if let Some(pbr) = config.pbr {
            self.world.insert(id, pbr);
        }
        if let Some(controls) = &config.controls {
            self.control_bindings_by_entity.insert(id, controls.clone());
        }
        self.restore_entity_sockets_from_saved(id, &config.sockets);
        if !config.bone_physics.is_empty() {
            self.restore_entity_bone_physics_from_saved(id, &config.bone_physics);
        }
        if let Some(projectile) = &config.projectile {
            self.restore_projectile_config_from_saved(id, projectile);
        }
    }
}
