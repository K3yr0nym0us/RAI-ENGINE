//! Proyectiles 3D: config de plantilla + instancias cinemáticas (editor/play).

use glam::{EulerRot, Quat, Vec3};
use rai_engine_core::scripting::ProjectileImpact;
use serde::{Deserialize, Serialize};

use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

pub const DEFAULT_PROJECTILE_SPEED: f32 = 20.0;
pub const DEFAULT_PROJECTILE_LIFETIME_S: f32 = 3.0;

pub const DEFAULT_MAX_BOUNCES: u32 = 3;
pub const DEFAULT_BOUNCE_SPEED_LOSS: f32 = 0.2;
/// Máximo de rebotes/pierce-hits a resolver en un mismo `dt` (evita bucles infinitos).
const MAX_HIT_STEPS_PER_TICK: usize = 8;

fn default_align_to_velocity() -> bool {
    true
}

fn default_max_bounces() -> u32 {
    DEFAULT_MAX_BOUNCES
}

fn default_bounce_speed_loss() -> f32 {
    DEFAULT_BOUNCE_SPEED_LOSS
}

fn default_gravity_scale() -> f32 {
    1.0
}

fn default_hardness() -> u32 {
    0
}

fn default_model_rotation() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

/// Parámetros de disparo persistidos en entidades categoría `projectile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectileConfig {
    pub speed: f32,
    pub lifetime_s: f32,
    /// Si true, aplica gravedad del mundo (multiplicada por `gravity_scale`).
    #[serde(default)]
    pub affected_by_gravity: bool,
    /// Multiplicador de gravedad del mundo (solo si `affected_by_gravity`).
    #[serde(default = "default_gravity_scale")]
    pub gravity_scale: f32,
    /// Orientar el mesh al vector de velocidad (-Z local = forward).
    #[serde(default = "default_align_to_velocity")]
    pub align_to_velocity: bool,
    /// Orientación del modelo dentro del proyectil (quaternion x,y,z,w):
    /// lleva la punta del modelo a -Z local. Identidad = el modelo ya mira a
    /// -Z. No depende de cómo esté colocada la plantilla en la escena.
    #[serde(default = "default_model_rotation")]
    pub model_rotation: [f32; 4],
    /// Id of the origin socket on the template; without one, the template Transform.
    #[serde(default)]
    pub muzzle_socket: Option<String>,
    /// Rebotes restantes iniciales al disparar.
    #[serde(default = "default_max_bounces")]
    pub max_bounces: u32,
    /// Fracción de velocidad perdida por rebote o pierce (0..1).
    #[serde(default = "default_bounce_speed_loss")]
    pub bounce_speed_loss: f32,
    /// Tier de dureza del proyectil (0 = atraviesa todo sin pérdida).
    #[serde(default = "default_hardness")]
    pub hardness: u32,
}

impl Default for ProjectileConfig {
    fn default() -> Self {
        Self {
            speed: DEFAULT_PROJECTILE_SPEED,
            lifetime_s: DEFAULT_PROJECTILE_LIFETIME_S,
            affected_by_gravity: false,
            gravity_scale: default_gravity_scale(),
            align_to_velocity: true,
            model_rotation: default_model_rotation(),
            muzzle_socket: None,
            max_bounces: DEFAULT_MAX_BOUNCES,
            bounce_speed_loss: DEFAULT_BOUNCE_SPEED_LOSS,
            hardness: 0,
        }
    }
}

impl ProjectileConfig {
    pub fn clamped(self) -> Self {
        let model_rotation = {
            let [x, y, z, w] = self.model_rotation;
            let q = Quat::from_xyzw(x, y, z, w);
            if q.is_finite() && q.length_squared() > 1e-8 {
                q.normalize().to_array()
            } else {
                default_model_rotation()
            }
        };
        Self {
            speed: self.speed.max(0.0),
            lifetime_s: self.lifetime_s.max(0.05),
            affected_by_gravity: self.affected_by_gravity,
            gravity_scale: self.gravity_scale.max(0.0),
            align_to_velocity: self.align_to_velocity,
            model_rotation,
            muzzle_socket: self
                .muzzle_socket
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            max_bounces: self.max_bounces.min(64),
            bounce_speed_loss: self.bounce_speed_loss.clamp(0.0, 1.0),
            hardness: self.hardness,
        }
    }

    /// Configurada orientación del modelo respecto al vuelo (-Z local = punta).
    pub fn model_rotation_quat(&self) -> Quat {
        let [x, y, z, w] = self.model_rotation;
        let q = Quat::from_xyzw(x, y, z, w);
        if q.is_finite() && q.length_squared() > 1e-8 {
            q.normalize()
        } else {
            Quat::IDENTITY
        }
    }
}

/// Instancia runtime (no se serializa en el manifiesto).
#[derive(Clone, Debug)]
pub struct ActiveProjectile {
    pub entity_id: EntityId,
    pub template_id: EntityId,
    pub shooter_id: Option<EntityId>,
    pub velocity: Vec3,
    pub age: f32,
    pub lifetime_s: f32,
    pub affected_by_gravity: bool,
    pub gravity_scale: f32,
    pub align_to_velocity: bool,
    /// Configured model orientation relative to flight (-Z local = nose).
    pub visual_offset: Quat,
    pub bounces_left: u32,
    pub bounce_speed_loss: f32,
    pub hardness: u32,
    /// Entidades a excluir del raycast de impacto (plantilla / tirador / pierce).
    pub exclude_entities: Vec<EntityId>,
}

fn projectile_rotation_for_velocity(visual_offset: Quat, velocity: Vec3) -> Quat {
    let vel = velocity.normalize_or_zero();
    if vel.length_squared() <= 1e-8 {
        return visual_offset;
    }
    // Yaw then pitch, so the mesh never rolls (also when firing backwards).
    let yaw = (-vel.x).atan2(-vel.z);
    let pitch = vel.y.clamp(-1.0, 1.0).asin();
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0) * visual_offset
}

/// Orientación del modelo de un disparo: sólo intervienen la orientación
/// configurada (`model_rotation`) y la dirección de vuelo. Dónde esté colocada
/// la plantilla en la escena no cambia cómo se ve el proyectil.
pub fn projectile_shot_rotation(config: &ProjectileConfig, dir: Vec3) -> Quat {
    let offset = config.model_rotation_quat();
    if config.align_to_velocity {
        projectile_rotation_for_velocity(offset, dir)
    } else {
        offset
    }
}

impl State {
    pub fn projectile_config_for(&self, entity_id: EntityId) -> ProjectileConfig {
        self.entity_projectile_config
            .get(&entity_id)
            .cloned()
            .unwrap_or_default()
            .clamped()
    }

    pub fn set_projectile_config(&mut self, entity_id: EntityId, config: ProjectileConfig) {
        let config = config.clamped();
        self.entity_projectile_config.insert(entity_id, config);
        self.emit_projectile_config_changed(entity_id);
    }

    pub fn restore_projectile_config_from_saved(
        &mut self,
        entity_id: EntityId,
        config: &ProjectileConfig,
    ) {
        self.entity_projectile_config
            .insert(entity_id, config.clone().clamped());
    }

    pub fn emit_projectile_config_changed(&self, entity_id: EntityId) {
        let config = self.projectile_config_for(entity_id);
        send_event(&EngineEvent::ProjectileConfigChanged {
            entity_id,
            speed: config.speed,
            lifetime_s: config.lifetime_s,
            affected_by_gravity: config.affected_by_gravity,
            gravity_scale: config.gravity_scale,
            align_to_velocity: config.align_to_velocity,
            model_rotation: config.model_rotation,
            muzzle_socket: config.muzzle_socket.clone(),
            max_bounces: config.max_bounces,
            bounce_speed_loss: config.bounce_speed_loss,
            hardness: config.hardness,
        });
    }

    pub fn entity_hardness_for(&self, entity_id: EntityId) -> u32 {
        self.entity_hardness.get(&entity_id).copied().unwrap_or(0)
    }

    pub fn set_entity_hardness(&mut self, entity_id: EntityId, hardness: u32) {
        self.entity_hardness.insert(entity_id, hardness);
    }

    pub fn entity_is_npc_for(&self, entity_id: EntityId) -> bool {
        self.entity_is_npc.get(&entity_id).copied().unwrap_or(false)
    }

    /// El personaje jugador nunca puede ser NPC.
    pub(crate) fn sanitize_entity_npc_flag(is_player: bool, requested_npc: bool) -> bool {
        !is_player && requested_npc
    }

    pub fn set_entity_npc(&mut self, entity_id: EntityId, is_npc: bool) {
        let is_player = self.play_character_entity == Some(entity_id);
        let effective = Self::sanitize_entity_npc_flag(is_player, is_npc);
        if is_player && is_npc {
            log::warn!(
                "[NPC] set_entity_npc rechazado: la entidad {} es el jugador",
                entity_id
            );
        }
        if effective {
            self.entity_is_npc.insert(entity_id, true);
        } else {
            self.entity_is_npc.remove(&entity_id);
        }
    }

    pub fn is_runtime_projectile(&self, entity_id: EntityId) -> bool {
        self.active_projectiles
            .iter()
            .any(|p| p.entity_id == entity_id)
    }

    /// Busca socket `name` en `host_id` o en hijos enganchados a ese host (arma en personaje).
    pub fn resolve_muzzle_world(&self, host_id: EntityId, socket_id: &str) -> Option<Transform> {
        if let Some(socket) = self.find_socket_on_host(host_id, socket_id)
            && let Some(world) = self.socket_world_for_entity(host_id, &socket)
        {
            return Some(world);
        }
        let child_hosts: Vec<EntityId> = self
            .entity_attachments
            .iter()
            .filter_map(|(child_id, attachment)| match &attachment.anchor {
                crate::engine3d::config_3d::entity_attachments::AttachmentAnchor::Socket {
                    host_entity_id,
                    ..
                } if *host_entity_id == host_id => Some(*child_id),
                _ => None,
            })
            .collect();
        for child_id in child_hosts {
            if let Some(socket) = self.find_socket_on_host(child_id, socket_id)
                && let Some(world) = self.socket_world_for_entity(child_id, &socket)
            {
                return Some(world);
            }
        }
        None
    }

    /// Dispara un clon cinemático de la plantilla `template_id`.
    /// Origen siempre en la plantilla (Transform o socket en la plantilla).
    /// `from_id` opcional: tirador a excluir de impactos (no cambia el origen).
    pub fn fire_projectile_from_template(
        &mut self,
        template_id: EntityId,
        from_id: Option<EntityId>,
        dir: Vec3,
        start: Option<Vec3>,
    ) -> Option<EntityId> {
        let meta = self.resolve_entity_save_meta(template_id)?;
        if meta.entity_category.as_deref() != Some("projectile") {
            log::warn!("[proyectil] plantilla {template_id} no es categoría projectile");
            return None;
        }
        let path = self.entity_asset_path_for_bounds(template_id).or_else(|| {
            if crate::engine3d::entity_save_meta::is_model_3d_asset_path(&meta.path) {
                Some(meta.path.clone())
            } else {
                None
            }
        })?;
        let template_t = self.world.get::<Transform>(template_id)?.clone();
        let config = self.projectile_config_for(template_id);
        let shooter_id = from_id.filter(|&id| id != 0 && id != template_id);

        let muzzle = config
            .muzzle_socket
            .as_deref()
            .and_then(|socket_id| self.resolve_muzzle_world(template_id, socket_id));

        let start = start.filter(|point| point.is_finite());
        let (origin, muzzle_rot) = if let Some(point) = start {
            (point, muzzle.map(|m| m.rotation))
        } else if let Some(m) = muzzle {
            (m.position, Some(m.rotation))
        } else {
            (template_t.position, None)
        };

        let dir = {
            let len = dir.length();
            if len > f32::EPSILON {
                dir / len
            } else if let Some(rot) = muzzle_rot {
                // Solo el socket muzzle define forward al disparar desde un host (arma/personaje).
                rot * Vec3::NEG_Z
            } else {
                // Plantilla en escena: trayectoria fija en mundo (-Z), independiente de girar el mesh.
                Vec3::NEG_Z
            }
        };
        let dir = {
            let len = dir.length();
            if len <= f32::EPSILON {
                log::warn!("[proyectil] fire ignorado: dirección nula tras resolver forward");
                return None;
            }
            dir / len
        };

        let visual_offset = config.model_rotation_quat();
        let rotation = projectile_shot_rotation(&config, dir).to_array();
        let scale = template_t.scale.to_array();

        let spawned = self.spawn_cached_model_from_save(
            &path,
            origin.to_array(),
            rotation,
            scale,
            Some(&format!("ProjectileRuntime_{template_id}")),
            Some("projectile".to_string()),
            None,
            false,
            "static",
            None,
            false,
        );
        let entity_id = match spawned {
            Ok(id) => id,
            Err(e) => {
                log::error!("[proyectil] no se pudo spawnear clon: {e}");
                return None;
            }
        };

        let mut exclude = vec![template_id, entity_id];
        if let Some(shooter) = shooter_id {
            exclude.push(shooter);
        }
        exclude.sort_unstable();
        exclude.dedup();

        self.active_projectiles.push(ActiveProjectile {
            entity_id,
            template_id,
            shooter_id,
            velocity: dir * config.speed,
            age: 0.0,
            lifetime_s: config.lifetime_s,
            affected_by_gravity: config.affected_by_gravity,
            gravity_scale: config.gravity_scale,
            align_to_velocity: config.align_to_velocity,
            visual_offset,
            bounces_left: config.max_bounces,
            bounce_speed_loss: config.bounce_speed_loss,
            hardness: config.hardness,
            exclude_entities: exclude,
        });
        log::info!(
            "[proyectil] disparado id={entity_id} plantilla={template_id} speed={} lifetime={} gravity={}×{} hardness={} max_bounces={}",
            config.speed,
            config.lifetime_s,
            config.affected_by_gravity,
            config.gravity_scale,
            config.hardness,
            config.max_bounces
        );
        Some(entity_id)
    }

    pub fn tick_projectiles(&mut self, dt: f32) {
        if self.active_projectiles.is_empty() || dt <= 0.0 {
            return;
        }
        let gravity = self.physics.gravity_magnitude();
        let mut expired = Vec::new();
        let mut hits: Vec<(EntityId, Option<EntityId>, Vec3, bool)> = Vec::new();
        let count = self.active_projectiles.len();

        for idx in 0..count {
            self.active_projectiles[idx].age += dt;
            if self.active_projectiles[idx].age >= self.active_projectiles[idx].lifetime_s {
                expired.push(self.active_projectiles[idx].entity_id);
                continue;
            }
            if self.active_projectiles[idx].affected_by_gravity
                && self.active_projectiles[idx].gravity_scale > 0.0
            {
                self.active_projectiles[idx].velocity.y -=
                    gravity * self.active_projectiles[idx].gravity_scale * dt;
            }
            let entity_id = self.active_projectiles[idx].entity_id;
            let Some(mut cursor) = self.world.get::<Transform>(entity_id).map(|t| t.position)
            else {
                expired.push(entity_id);
                continue;
            };

            let mut remaining = self.active_projectiles[idx].velocity * dt;
            let mut stopped = false;

            for _ in 0..MAX_HIT_STEPS_PER_TICK {
                let dist = remaining.length();
                if dist <= 1e-6 {
                    break;
                }
                let dir = remaining / dist;
                let exclude_ids = self.active_projectiles[idx].exclude_entities.clone();
                let exclude: Vec<_> = exclude_ids
                    .iter()
                    .filter_map(|&id| self.physics.collider_handle_for_entity(id))
                    .collect();
                let Some((toi, handle, normal)) =
                    self.physics.raycast_first_hit(cursor, dir, dist, &exclude)
                else {
                    cursor += remaining;
                    remaining = Vec3::ZERO;
                    break;
                };

                let pos = cursor + dir * toi;
                let hit_entity = self.physics.entity_for_collider(handle);
                let hit_normal = if normal.length_squared() > 1e-8 {
                    normal.normalize()
                } else {
                    Vec3::Y
                };
                let entity_h = hit_entity
                    .map(|id| self.entity_hardness.get(&id).copied().unwrap_or(0))
                    .unwrap_or(0);
                let proj_h = self.active_projectiles[idx].hardness;
                let bounces_left = self.active_projectiles[idx].bounces_left;
                let bounce_loss = self.active_projectiles[idx].bounce_speed_loss;
                let outcome = rai_engine_core::projectile_hardness::resolve_hardness_hit(
                    proj_h,
                    entity_h,
                    bounces_left,
                    bounce_loss,
                );

                match outcome {
                    rai_engine_core::projectile_hardness::HardnessHitOutcome::Ignore => {
                        if let Some(id) = hit_entity {
                            let exclude = &mut self.active_projectiles[idx].exclude_entities;
                            if !exclude.contains(&id) {
                                exclude.push(id);
                            }
                        }
                        remaining = dir * (dist - toi).max(0.0);
                        cursor = pos + dir * 0.01;
                        hits.push((entity_id, hit_entity, pos, false));
                    }
                    rai_engine_core::projectile_hardness::HardnessHitOutcome::Pierce {
                        speed_retain,
                    } => {
                        if let Some(id) = hit_entity {
                            let exclude = &mut self.active_projectiles[idx].exclude_entities;
                            if !exclude.contains(&id) {
                                exclude.push(id);
                            }
                        }
                        self.active_projectiles[idx].velocity *= speed_retain;
                        let leftover = (dist - toi).max(0.0) * speed_retain;
                        remaining =
                            self.active_projectiles[idx].velocity.normalize_or_zero() * leftover;
                        cursor = pos + dir * 0.01;
                        hits.push((entity_id, hit_entity, pos, false));
                    }
                    rai_engine_core::projectile_hardness::HardnessHitOutcome::Bounce {
                        speed_retain,
                    } => {
                        let v = self.active_projectiles[idx].velocity;
                        let reflected = v - 2.0 * v.dot(hit_normal) * hit_normal;
                        self.active_projectiles[idx].velocity = reflected * speed_retain;
                        self.active_projectiles[idx].bounces_left =
                            self.active_projectiles[idx].bounces_left.saturating_sub(1);
                        if let Some(id) = hit_entity {
                            let exclude = &mut self.active_projectiles[idx].exclude_entities;
                            if !exclude.contains(&id) {
                                exclude.push(id);
                            }
                        }
                        cursor = pos + hit_normal * 0.02;
                        remaining = Vec3::ZERO;
                        hits.push((entity_id, hit_entity, pos, true));
                        break;
                    }
                    rai_engine_core::projectile_hardness::HardnessHitOutcome::Stop => {
                        cursor = pos;
                        remaining = Vec3::ZERO;
                        hits.push((entity_id, hit_entity, pos, false));
                        expired.push(entity_id);
                        stopped = true;
                        break;
                    }
                }
            }

            let align = self.active_projectiles[idx].align_to_velocity;
            let visual_offset = self.active_projectiles[idx].visual_offset;
            let velocity = self.active_projectiles[idx].velocity;
            cursor += remaining;
            if let Some(t) = self.world.get_mut::<Transform>(entity_id) {
                t.position = cursor;
                if align {
                    t.rotation = projectile_rotation_for_velocity(visual_offset, velocity);
                }
            }
            let _ = stopped;
        }

        for (projectile_id, hit_entity_id, position, bounced) in hits {
            send_event(&EngineEvent::ProjectileHit {
                projectile_id,
                hit_entity_id,
                position: position.to_array(),
                bounced,
            });
            self.run_projectile_hit_script(projectile_id, hit_entity_id, position, bounced);
        }
        for id in expired {
            self.despawn_runtime_projectile(id);
        }
    }

    /// `on_projectile_hit` of the entity that was hit and of the template.
    fn run_projectile_hit_script(
        &mut self,
        projectile_id: EntityId,
        target_id: Option<EntityId>,
        position: Vec3,
        bounced: bool,
    ) {
        if !self.preview_playing {
            return;
        }
        let Some(projectile) = self
            .active_projectiles
            .iter()
            .find(|p| p.entity_id == projectile_id)
        else {
            return;
        };
        let impact = ProjectileImpact {
            projectile_id,
            template_id: projectile.template_id,
            shooter_id: projectile.shooter_id,
            target_id,
            position: position.to_array(),
            bounced,
        };
        let snapshot = target_id.and_then(|id| self.build_script_snapshot(id));
        self.sync_script_world();
        self.prepare_control_script_input();
        let commands = self
            .script_engine
            .run_projectile_hit_hook(&impact, snapshot.as_ref());
        self.apply_script_commands(commands);
    }

    pub fn clear_active_projectiles(&mut self) {
        let ids: Vec<EntityId> = self
            .active_projectiles
            .iter()
            .map(|p| p.entity_id)
            .collect();
        for id in ids {
            self.despawn_runtime_projectile(id);
        }
        self.active_projectiles.clear();
    }

    /// Elimina un proyectil runtime sin undo de editor.
    pub fn despawn_runtime_projectile(&mut self, id: EntityId) {
        self.active_projectiles.retain(|p| p.entity_id != id);
        if self.world.get::<Transform>(id).is_none() {
            return;
        }
        self.selected_entities.retain(|&e| e != id);
        if Some(id) == self.selected_entity {
            self.selected_entity = self.selected_entities.last().copied();
        }
        if self.selected_entities.is_empty() && self.selected_entity.is_none() {
            send_event(&EngineEvent::EntityDeselected);
        }
        if Some(id) == self.hovered_entity {
            self.hovered_entity = None;
            send_event(&EngineEvent::EntityUnhovered);
        }
        self.physics.remove_entity_body(id);
        self.scenario_entities.retain(|&e| e != id);
        self.character_entities.retain(|&e| e != id);
        self.collider_entities.retain(|&e| e != id);
        self.execution_area_entities.retain(|&e| e != id);
        self.unbind_model_animations(id);
        self.animations.remove(&id);
        self.active_animations.remove(&id);
        self.anim_saved_transforms.remove(&id);
        self.control_bindings_by_entity.remove(&id);
        self.script_engine.detach_entity(id);
        self.save_registry.remove_entity(id);
        self.entity_blueprint_ids.remove(&id);
        self.entity_colision.remove(&id);
        self.entity_hardness.remove(&id);
        self.entity_projectile_config.remove(&id);
        self.clear_entity_attachments_for_removed(id);
        self.world.despawn(id);
        send_event(&EngineEvent::EntityRemoved {
            id,
            kind: "model".to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mesh_nose_follows_the_flight_without_rolling() {
        // A template authored with its nose on its own +X, lying towards -Z.
        let template = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        for dir in [
            Vec3::NEG_Z,
            Vec3::Z,
            Vec3::X,
            Vec3::new(-1.0, 0.7, 0.4).normalize(),
        ] {
            let rotation = projectile_rotation_for_velocity(template, dir * 30.0);
            assert!((rotation * Vec3::X).distance(dir) < 1e-4, "{dir}");
            assert!((rotation * Vec3::Y).y > 0.0, "upside down at {dir}");
        }
    }

    #[test]
    fn model_rotation_is_normalized_and_invalid_values_fall_back_to_identity() {
        let zero = ProjectileConfig {
            model_rotation: [0.0; 4],
            ..Default::default()
        }
        .clamped();
        assert_eq!(zero.model_rotation, [0.0, 0.0, 0.0, 1.0]);
        let nan = ProjectileConfig {
            model_rotation: [f32::NAN, 0.0, 0.0, 1.0],
            ..Default::default()
        }
        .clamped();
        assert_eq!(nan.model_rotation, [0.0, 0.0, 0.0, 1.0]);
        let half_turn = ProjectileConfig {
            model_rotation: [0.0, 2.0, 0.0, 0.0],
            ..Default::default()
        }
        .clamped();
        assert!((half_turn.model_rotation_quat() * Vec3::Z).distance(Vec3::NEG_Z) < 1e-4);
    }

    #[test]
    fn shot_orientation_uses_the_configured_model_rotation_and_flight() {
        let dirs = [
            Vec3::NEG_Z,
            Vec3::Z,
            Vec3::X,
            Vec3::NEG_X,
            Vec3::new(-1.0, 0.7, 0.4).normalize(),
            Vec3::new(0.3, -0.8, 0.5).normalize(),
        ];
        // Default: the model's nose is local -Z.
        let default = ProjectileConfig::default();
        for dir in dirs {
            let rotation = projectile_shot_rotation(&default, dir * 30.0);
            assert!((rotation * Vec3::NEG_Z).distance(dir) < 1e-4, "{dir}");
            assert!((rotation * Vec3::Y).y >= 0.0, "upside down at {dir}");
        }
        // A model whose nose is local +X: turn it so +X looks at -Z.
        let x_nose = ProjectileConfig {
            model_rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array(),
            ..Default::default()
        };
        for dir in dirs {
            let rotation = projectile_shot_rotation(&x_nose, dir * 30.0);
            assert!((rotation * Vec3::X).distance(dir) < 1e-4, "{dir}");
            assert!((rotation * Vec3::Y).y >= 0.0, "upside down at {dir}");
        }
        // Not aligning to the flight keeps the configured orientation as is.
        let offset = Quat::from_euler(EulerRot::YXZ, 0.4, -0.3, 0.2);
        let fixed = ProjectileConfig {
            align_to_velocity: false,
            model_rotation: offset.to_array(),
            ..Default::default()
        };
        let rotation = projectile_shot_rotation(&fixed, Vec3::X);
        assert!(rotation.abs_diff_eq(offset, 1e-4), "{rotation} {offset}");
    }

    #[test]
    fn player_can_never_be_npc() {
        // Player + requested NPC => must be cleared/refused.
        assert!(!State::sanitize_entity_npc_flag(true, true));
        // Player + not NPC => stays cleared.
        assert!(!State::sanitize_entity_npc_flag(true, false));
        // Non-player can be NPC.
        assert!(State::sanitize_entity_npc_flag(false, true));
        // Non-player can be not NPC.
        assert!(!State::sanitize_entity_npc_flag(false, false));
    }
}
