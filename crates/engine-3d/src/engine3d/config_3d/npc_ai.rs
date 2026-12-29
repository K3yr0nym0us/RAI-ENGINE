//! Play-mode behaviour of NPC entities: stand still, patrol or chase the player
//! and hurt them on contact. NPCs move with the same capsule collision as the
//! player; there is no pathfinding, so they slide along obstacles.

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::engine3d::config_3d::helpers::physics_half_extents_for_model;
use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;

const ATTACK_COOLDOWN_S: f32 = 1.0;
/// Extra gap over the NPC radius at which it stops and can hit the player.
const ATTACK_REACH: f32 = 0.8;
/// Height difference beyond which the player is neither seen nor hit.
const MAX_HEIGHT_GAP: f32 = 2.5;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NpcBehavior {
    #[default]
    Idle,
    /// Walks back and forth along its facing direction.
    Patrol,
    /// Patrols until it sees the player, then follows them.
    Chase,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NpcAiConfig {
    pub behavior: NpcBehavior,
    /// Metres per second.
    pub speed: f32,
    /// Metres at which a chasing NPC notices the player.
    pub vision_range: f32,
    /// Metres walked to each side of the start point; 0 stays in place.
    pub patrol_radius: f32,
    /// Life taken from the player per hit; 0 is harmless.
    pub damage: f32,
}

impl Default for NpcAiConfig {
    fn default() -> Self {
        Self {
            behavior: NpcBehavior::Idle,
            speed: 2.5,
            vision_range: 10.0,
            patrol_radius: 3.0,
            damage: 10.0,
        }
    }
}

impl NpcAiConfig {
    /// Keeps values from saves and IPC finite and within playable limits.
    pub fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        let clamp = |value: f32, max: f32, fallback: f32| {
            if value.is_finite() {
                value.clamp(0.0, max)
            } else {
                fallback
            }
        };
        self.speed = clamp(self.speed, 20.0, defaults.speed);
        self.vision_range = clamp(self.vision_range, 200.0, defaults.vision_range);
        self.patrol_radius = clamp(self.patrol_radius, 100.0, defaults.patrol_radius);
        self.damage = clamp(self.damage, 10_000.0, defaults.damage);
        self
    }
}

/// State of one NPC while the game is running.
pub struct NpcRuntime {
    home: Vec3,
    patrol_axis: Vec3,
    patrol_sign: f32,
    last_seen: Option<Vec3>,
    fall_speed: f32,
    cooldown: f32,
    /// Body type to give back when play stops.
    body_type: Option<String>,
}

/// Point `npc` should walk to, or `None` to stay.
fn walk_target(config: &NpcAiConfig, runtime: &NpcRuntime, npc: Vec3) -> Option<Vec3> {
    if config.behavior == NpcBehavior::Idle {
        return None;
    }
    if config.behavior == NpcBehavior::Chase
        && let Some(seen) = runtime.last_seen
    {
        return Some(seen);
    }
    if config.patrol_radius <= 0.0 {
        // Guards go back to their post after losing the player.
        return (flat(runtime.home - npc).length() > 0.2).then_some(runtime.home);
    }
    Some(runtime.home + runtime.patrol_axis * config.patrol_radius * runtime.patrol_sign)
}

fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

impl State {
    pub fn entity_npc_ai_for(&self, id: EntityId) -> Option<NpcAiConfig> {
        self.entity_is_npc_for(id)
            .then(|| self.entity_npc_ai.get(&id).copied())
            .flatten()
    }

    /// Stores the behaviour and marks the entity as NPC; the player is refused.
    pub fn set_npc_ai(&mut self, id: EntityId, config: NpcAiConfig) {
        if self.world.get::<Transform>(id).is_none() {
            return;
        }
        self.set_entity_npc(id, true);
        if self.entity_is_npc_for(id) {
            self.entity_npc_ai.insert(id, config.sanitized());
        }
    }

    pub fn start_npc_ai(&mut self) {
        self.npc_runtime.clear();
        let ids: Vec<EntityId> = self.entity_npc_ai.keys().copied().collect();
        for id in ids {
            if self.entity_npc_ai_for(id).is_none() {
                continue;
            }
            let Some(t) = self.world.get::<Transform>(id) else {
                continue;
            };
            let axis = flat(t.rotation * Vec3::Z).normalize_or(Vec3::Z);
            let runtime = NpcRuntime {
                home: t.position,
                patrol_axis: axis,
                patrol_sign: 1.0,
                last_seen: None,
                fall_speed: 0.0,
                cooldown: 0.0,
                body_type: self
                    .physics
                    .has_physics(id)
                    .then(|| self.physics.get_body_type(id).to_string()),
            };
            // A dynamic body would fight the scripted movement.
            if runtime.body_type.is_some() {
                self.set_entity_physics_from_mesh_aabb(id, "kinematic");
            }
            self.npc_runtime.insert(id, runtime);
        }
    }

    /// Gives NPCs their body back; a level restart also puts them where the
    /// editor had them.
    pub fn stop_npc_ai(&mut self) {
        let keep = self.play_scenes.keeps_play_results();
        for (id, runtime) in std::mem::take(&mut self.npc_runtime) {
            if !keep
                && let Some(snapshot) = self.preview_entity_transform_snapshots.get(&id).copied()
                && let Some(t) = self.world.get_mut::<Transform>(id)
            {
                t.position = snapshot.position;
                t.rotation = snapshot.rotation;
            }
            if let Some(body_type) = runtime.body_type {
                self.set_entity_physics_from_mesh_aabb(id, &body_type);
            }
        }
    }

    pub fn tick_npc_ai(&mut self, dt: f32) {
        if !self.preview_playing || self.npc_runtime.is_empty() || self.ui_menu_open() || dt <= 0.0
        {
            return;
        }
        let dt = dt.min(0.05);
        let mut runtimes = std::mem::take(&mut self.npc_runtime);
        let mut damage = 0.0;
        for (&id, runtime) in &mut runtimes {
            damage += self.tick_one_npc(id, runtime, dt);
        }
        self.npc_runtime = runtimes;
        if damage > 0.0 {
            self.damage_life(damage);
        }
    }

    /// Returns the damage dealt to the player this tick.
    fn tick_one_npc(&mut self, id: EntityId, runtime: &mut NpcRuntime, dt: f32) -> f32 {
        let (Some(config), Some(t)) = (
            self.entity_npc_ai_for(id),
            self.world.get::<Transform>(id).cloned(),
        ) else {
            return 0.0;
        };
        let scale = t.scale.abs();
        let bounds = self.entity_model_local_bounds(id);
        let half = physics_half_extents_for_model(scale.to_array(), bounds);
        // Models may have their origin at the feet or at the centre.
        let feet_offset = bounds.map_or(-half[1], |(min, _)| min[1] * scale.y);
        let radius = half[0].min(half[2]).clamp(0.2, 0.6);
        let half_height = PhysicsWorld::capsule_half_height_from_scale(half[1] * 2.0, radius);
        let feet = t.position + Vec3::Y * feet_offset;

        let mut exclude = self.play_character_movement_excluded_colliders();
        exclude.extend(self.physics.collider_handle_for_entity(id));

        let player = self
            .has_play_character()
            .then(|| self.play_character_feet_position());
        let reach = radius + ATTACK_REACH;
        let mut touching = false;
        if let Some(player) = player {
            let offset = player - feet;
            let level = offset.y.abs() <= MAX_HEIGHT_GAP;
            let distance = flat(offset).length();
            touching = level && distance <= reach + 0.1;
            let eye = feet + Vec3::Y * (half_height + radius) * 1.6;
            let target = player + Vec3::Y * 1.2;
            let sight = target - eye;
            let visible = level
                && distance <= config.vision_range
                && self
                    .physics
                    .raycast_first_hit(eye, sight, sight.length(), &exclude)
                    .is_none();
            if visible {
                runtime.last_seen = Some(player);
            }
        }

        let chasing = config.behavior == NpcBehavior::Chase && runtime.last_seen.is_some();
        let mut horizontal = Vec3::ZERO;
        let mut facing = None;
        if let Some(target) = walk_target(&config, runtime, feet) {
            let offset = flat(target - feet);
            let stop = if chasing { reach } else { 0.15 };
            facing = offset.try_normalize();
            // The margin absorbs rounding; without it the NPC creeps forever.
            if offset.length() > stop + 0.02 {
                let step = config.speed.min((offset.length() - stop) / dt);
                horizontal = facing.unwrap_or(Vec3::ZERO) * step;
            } else if chasing {
                // Reached the last place the player was seen and they are gone.
                if player.is_none_or(|p| flat(p - target).length() > reach) {
                    runtime.last_seen = None;
                }
            } else {
                runtime.patrol_sign = -runtime.patrol_sign;
            }
        }

        runtime.fall_speed -= self.physics.gravity_magnitude() * dt;
        let velocity = horizontal + Vec3::Y * runtime.fall_speed;
        let (new_feet, on_floor) = self.physics.move_character_capsule_at_feet(
            feet,
            Vec3::Y,
            velocity,
            dt,
            radius,
            half_height,
            0.0,
            &exclude,
        );
        if on_floor {
            runtime.fall_speed = 0.0;
        }
        // A wall on the way turns a patrol around.
        let wanted = horizontal.length() * dt;
        if !chasing && wanted > 1e-4 && flat(new_feet - feet).length() < wanted * 0.2 {
            runtime.patrol_sign = -runtime.patrol_sign;
        }

        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position += new_feet - feet;
            if let Some(dir) = facing {
                t.rotation = Quat::from_rotation_y(dir.x.atan2(dir.z));
            }
        }
        if runtime.body_type.is_some() && new_feet.distance_squared(feet) > 1e-8 {
            self.set_entity_physics_from_mesh_aabb(id, "kinematic");
        }

        runtime.cooldown = (runtime.cooldown - dt).max(0.0);
        if touching && config.damage > 0.0 && runtime.cooldown <= 0.0 {
            runtime.cooldown = ATTACK_COOLDOWN_S;
            return config.damage;
        }
        0.0
    }
}

#[cfg(test)]
#[path = "npc_ai_tests.rs"]
mod tests;
