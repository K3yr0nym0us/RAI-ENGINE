//! Terrain footsteps: detects steps of moving entities, samples the surface
//! under each foot (terrain blend layers and water) and runs the scene script
//! event that chooses the sound. Mixing settings are shared with the editor
//! and Rhai.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use rai_engine_core::built_in_sounds::{BuiltInAudio, BuiltInSound};
use rai_engine_core::footsteps::{
    FootstepEntityState, FootstepEvent, FootstepFoot, FootstepMaterial, FootstepSettings,
    clamp_volume,
};
use rai_engine_core::player_ui::game_menu::{GameMenuHost, MenuClip};

use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_KEYBOARD_SPEED;
use crate::engine3d::ecs::{Hidden, NonSelectable, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::engine::audio::DecodedAudio;

/// Distance between the center of the body and the foot that steps.
const FOOT_LATERAL_OFFSET: f32 = 0.11;
/// Speed above which a horizontal move is treated as a teleport instead of a step.
const MAX_WALK_SPEED: f32 = 25.0;
/// Maximum horizontal distance in one frame before resetting the stride.
const MAX_STEP_JUMP: f32 = 4.0;
/// Minimum speed in m/s to count a step.
const MIN_WALK_SPEED: f32 = 0.2;
/// Speed over the walk speed that counts as running.
const RUN_SPEED_RATIO: f32 = 1.15;
/// Water shallower than this above the floor still counts as wading.
const MAX_WADE_DEPTH: f32 = 1.5;
/// Feet above the water surface by less than this are not in water.
const WATER_MARGIN: f32 = 0.02;

/// Explicit per-entity footstep configuration (`set_footstep_entity`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootstepEntityConfig {
    pub enabled: bool,
    pub intensity: f32,
}

/// Per-entity configurations. Those set while editing survive play; those set
/// during play take precedence and are dropped when the run ends.
#[derive(Clone, Default)]
pub struct FootstepEntityConfigs {
    edit: HashMap<u32, FootstepEntityConfig>,
    play: HashMap<u32, FootstepEntityConfig>,
}

impl FootstepEntityConfigs {
    pub fn set(&mut self, id: u32, config: FootstepEntityConfig, playing: bool) {
        let map = if playing {
            &mut self.play
        } else {
            &mut self.edit
        };
        map.insert(id, config);
    }

    #[must_use]
    pub fn get(&self, id: u32) -> Option<FootstepEntityConfig> {
        self.play.get(&id).or_else(|| self.edit.get(&id)).copied()
    }

    pub fn clear_play(&mut self) {
        self.play.clear();
    }

    /// The world is being replaced and its entity ids may be reused.
    pub fn clear(&mut self) {
        self.edit.clear();
        self.play.clear();
    }
}

/// Whether an entity can produce footsteps: the player, characters, NPCs and
/// animals or creatures, plus any entity explicitly turned on. Attached
/// entities never walk and an explicit "off" always wins.
fn is_walker(
    is_player: bool,
    is_character: bool,
    is_npc: bool,
    category: Option<&str>,
    attached: bool,
    configured: Option<bool>,
) -> bool {
    if attached {
        return false;
    }
    configured.unwrap_or(
        is_player
            || is_character
            || is_npc
            || matches!(category, Some("character" | "animal" | "creature")),
    )
}

/// Footstep runtime of the 3D engine: settings, per-entity state, decoded
/// footstep clips and the pitch random generator.
pub struct FootstepsRuntime {
    pub settings: FootstepSettings,
    /// Stride tracking of the current play run.
    pub entities: HashMap<u32, FootstepEntityState>,
    pub configs: FootstepEntityConfigs,
    clips: HashMap<String, MenuClip>,
    rng: u64,
}

impl Default for FootstepsRuntime {
    fn default() -> Self {
        Self {
            settings: FootstepSettings::default(),
            entities: HashMap::new(),
            configs: FootstepEntityConfigs::default(),
            clips: HashMap::new(),
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl FootstepsRuntime {
    /// Forgets tracked entities, per-run configurations and decoded clips when
    /// play stops; settings and edit-time configurations stay.
    pub fn reset_play(&mut self) {
        self.reset_entities();
        self.clips.clear();
    }

    /// Forgets everything tied to entity ids when the scene is replaced.
    pub fn reset_scene(&mut self) {
        self.entities.clear();
        self.configs.clear();
    }

    /// Fresh stride state for a new run.
    pub fn reset_entities(&mut self) {
        self.entities.clear();
        self.configs.clear_play();
    }

    /// Next random value in `0..1`.
    pub fn next_unit(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        let value = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        value as f32 / (1u32 << 24) as f32
    }
}

/// `smoothstep(edge0, edge1, x)` used by the terrain shader.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash12(cell: (i32, i32)) -> f32 {
    let qx = (cell.0 as u32).wrapping_mul(1_597_334_673);
    let qy = (cell.1 as u32).wrapping_mul(3_812_015_801);
    let n = (qx ^ qy).wrapping_mul(1_597_334_673);
    n as f32 / u32::MAX as f32
}

fn value_noise(p: (f32, f32)) -> f32 {
    let ix = p.0.floor();
    let iy = p.1.floor();
    let fx = p.0 - ix;
    let fy = p.1 - iy;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let (x, y) = (ix as i32, iy as i32);
    let a = hash12((x, y));
    let b = hash12((x + 1, y));
    let c = hash12((x, y + 1));
    let d = hash12((x + 1, y + 1));
    let top = a + (b - a) * sx;
    let bottom = c + (d - c) * sx;
    top + (bottom - top) * sy
}

/// `patch_noise` of `forward.frag`: clay patches in the terrain blend.
fn patch_noise(p: (f32, f32)) -> f32 {
    let warp_x = value_noise((p.0 * 1.3 + 5.2, p.1 * 1.3 + 1.3));
    let warp_y = value_noise((p.0 * 1.3 + 1.7, p.1 * 1.3 + 9.2));
    let p = (p.0 + 0.8 * (warp_x - 0.5), p.1 + 0.8 * (warp_y - 0.5));
    let a = value_noise((0.8 * p.0 + 0.6 * p.1, -0.6 * p.0 + 0.8 * p.1));
    let q = (0.6 * p.0 - 0.8 * p.1, 0.8 * p.0 + 0.6 * p.1);
    let b = value_noise((q.0 * 2.7 + 17.0, q.1 * 2.7 + 17.0));
    a * 0.6 + b * 0.4
}

/// Weights of the eight terrain layers of `TERRAIN_LAYERS` (grass, dirt, clay,
/// sand, stone, snow, mud, forest) at a surface point, following
/// `forward.frag::terrain_materials`. `rel_x`/`rel_z` are 0..1 inside the
/// generated column and `world_x`/`world_z` place the clay patches.
#[must_use]
pub fn terrain_layer_weights_at(
    splat: &[u8],
    forest: &[u8],
    dim: u32,
    rel_x: f32,
    rel_z: f32,
    world_x: f32,
    world_z: f32,
    normal_y: f32,
) -> Option<[f32; 8]> {
    let side = dim as usize;
    if side == 0 || splat.len() < side * side * 4 {
        return None;
    }
    let tx = ((rel_x.clamp(0.0, 0.999_999) * dim as f32).floor() as usize).min(side - 1);
    let tz = ((rel_z.clamp(0.0, 0.999_999) * dim as f32).floor() as usize).min(side - 1);
    let at = (tz * side + tx) * 4;
    let w = [
        f32::from(splat[at]) / 255.0,
        f32::from(splat[at + 1]) / 255.0,
        f32::from(splat[at + 2]) / 255.0,
        f32::from(splat[at + 3]) / 255.0,
    ];
    let forest_w = forest
        .get(at)
        .copied()
        .map_or(0.0, |v| f32::from(v) / 255.0);
    let slope = (1.0 - normal_y.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let dirt_k = smoothstep(0.12, 0.38, slope);
    let clay_k =
        (1.0 - dirt_k) * smoothstep(0.60, 0.76, patch_noise((world_x * 0.04, world_z * 0.04)));
    let covered = w[0] + w[1] + w[2] + w[3] + forest_w;
    let mud_w = (1.0 - covered).max(0.0);
    let sum = (covered + mud_w).max(0.001);
    let ground_w = w[0] / sum;
    Some([
        ground_w * (1.0 - clay_k) * (1.0 - dirt_k),
        ground_w * dirt_k,
        ground_w * clay_k * (1.0 - dirt_k),
        w[2] / sum,
        w[1] / sum,
        w[3] / sum,
        mud_w / sum,
        forest_w / sum,
    ])
}

/// Surface slope (`normal_y`) when the first hit below the feet is a terrain
/// chunk. `hit` is the name of the entity owning the hit collider and its
/// normal; anything else (floor, bridge, prop or nothing) is not terrain.
fn terrain_underfoot(hit: Option<(Option<&str>, f32)>) -> Option<f32> {
    match hit {
        Some((Some("TerrainChunk"), normal_y)) => Some(normal_y.clamp(0.0, 1.0)),
        _ => None,
    }
}

/// Dominant terrain layer of a set of weights.
#[must_use]
pub fn dominant_material(weights: &[f32; 8]) -> FootstepMaterial {
    let mut best = 0usize;
    for (index, weight) in weights.iter().enumerate() {
        if *weight > weights[best] {
            best = index;
        }
    }
    FootstepMaterial::from_terrain_layer(best).unwrap_or(FootstepMaterial::Default)
}

impl State {
    /// Applies one footstep setting by script/editor key.
    pub fn set_footstep_setting(&mut self, key: &str, value: f32) -> bool {
        let changed = self.footsteps.settings.set(key, value);
        if changed {
            self.script_engine
                .set_footstep_settings(self.footsteps.settings.clone());
        }
        changed
    }

    /// Per-entity footsteps on/off and intensity multiplier.
    pub fn set_footstep_entity(&mut self, id: u32, enabled: bool, intensity: f32) {
        let config = FootstepEntityConfig {
            enabled,
            intensity: clamp_volume(intensity),
        };
        self.footsteps.configs.set(id, config, self.preview_playing);
    }

    /// Decoded clip for a built-in or project sound, cached for the play run.
    fn footstep_clip(&mut self, sound: &str) -> Option<MenuClip> {
        if let Some(clip) = self.footsteps.clips.get(sound) {
            return Some(clip.clone());
        }
        let clip = if let Some(built_in) = BuiltInSound::from_id(sound) {
            let bytes = match built_in.audio() {
                BuiltInAudio::MenuTone(_) => None,
                BuiltInAudio::Wav(bytes) | BuiltInAudio::Ogg(bytes) => Some(bytes),
            }?;
            self.decode_builtin_clip(sound, bytes)?
        } else {
            self.load_project_clip(sound)?
        };
        self.footsteps.clips.insert(sound.to_string(), clip.clone());
        Some(clip)
    }

    /// Plays the footstep sound chosen by the script: its gain is the master
    /// and material volume times `volume`, its pitch is randomized inside the
    /// configured spread and it becomes inaudible past `max_distance`.
    pub fn play_footstep_sound(
        &mut self,
        material: &str,
        sound: &str,
        position: [f32; 3],
        volume: f32,
    ) {
        let material = FootstepMaterial::from_id(material).unwrap_or(FootstepMaterial::Default);
        let settings = self.footsteps.settings.clone();
        let volume = clamp_volume(volume);
        let gain = settings.master_volume * settings.volume(material) * volume;
        if gain <= 0.001 {
            return;
        }
        let Some(clip) = self.footstep_clip(sound) else {
            log::warn!("[footstep] sonido desconocido: {sound}");
            return;
        };
        let unit = self.footsteps.next_unit();
        let pitch = settings.pitch_at(unit);
        let audio = std::sync::Arc::new(DecodedAudio {
            samples: clip.samples,
            channels: clip.channels,
            sample_rate: clip.sample_rate,
        });
        self.play_audio_at_range_internal(
            audio,
            Vec3::from_array(position),
            gain,
            pitch,
            settings.max_distance,
        );
    }

    /// Surface material under a foot: water when wading, otherwise the
    /// dominant weight of the terrain blend when a terrain chunk is what is
    /// stood on, or the default floor (objects carry no material of their own).
    pub fn footstep_material_at(&self, foot: Vec3, entity: u32) -> FootstepMaterial {
        if let Some((level, floor)) = self.water.surface_at(foot.x, foot.z)
            && level > foot.y + WATER_MARGIN
            && floor <= foot.y + 0.25
            && level - foot.y <= MAX_WADE_DEPTH
        {
            return FootstepMaterial::Water;
        }
        let cell = self.worldgen.chunk_cell;
        if cell <= 0.0 {
            return FootstepMaterial::Default;
        }
        let rel = foot - self.worldgen.scene_offset;
        let col_x = (rel.x / cell).floor() as i32;
        let col_z = (rel.z / cell).floor() as i32;
        let Some(column) = self.worldgen.footstep_columns.get(&(col_x, col_z)) else {
            return FootstepMaterial::Default;
        };
        let rel_x = rel.x / cell - col_x as f32;
        let rel_z = rel.z / cell - col_z as f32;
        let mut feet = foot;
        let exclude: Vec<_> = if Some(entity) == self.play_character_entity {
            self.play_character_movement_excluded_colliders()
        } else {
            // Models may have their origin at the centre instead of the feet.
            if let (Some((min, _)), Some(transform)) = (
                self.entity_model_local_bounds(entity),
                self.world.get::<Transform>(entity),
            ) {
                feet.y += min[1] * transform.scale.y.abs();
            }
            self.physics
                .collider_handle_for_entity(entity)
                .into_iter()
                .collect()
        };
        let hit = self
            .physics
            .raycast_first_hit(feet + Vec3::Y * 0.35, Vec3::NEG_Y, 1.1, &exclude)
            .map(|(_, collider, normal)| {
                let name = self
                    .physics
                    .entity_for_collider(collider)
                    .and_then(|id| self.world.name(id));
                (name, normal.y)
            });
        let Some(normal_y) = terrain_underfoot(hit) else {
            return FootstepMaterial::Default;
        };
        terrain_layer_weights_at(
            &column.splat,
            &column.forest,
            column.dim,
            rel_x,
            rel_z,
            foot.x,
            foot.z,
            normal_y,
        )
        .map(|weights| dominant_material(&weights))
        .unwrap_or(FootstepMaterial::Default)
    }

    /// Detects footsteps of every walking entity once per play frame and runs
    /// the scene script event for each step.
    pub fn update_footsteps(&mut self) {
        if !self.preview_playing {
            return;
        }
        let dt = self.delta_time;
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.script_engine
            .set_footstep_settings(self.footsteps.settings.clone());
        let stride = self.footsteps.settings.stride.clamp(0.2, 3.0);
        let settings = self.footsteps.settings.clone();
        let ids = self.world.entities().to_vec();
        let alive: HashSet<u32> = ids.iter().copied().collect();
        self.footsteps.entities.retain(|id, _| alive.contains(id));
        let projectiles: HashSet<u32> = self
            .active_projectiles
            .iter()
            .map(|projectile| projectile.entity_id)
            .collect();
        let player = self.play_character_entity;
        let mut events = Vec::new();
        for id in ids {
            if self.world.get::<NonSelectable>(id).is_some()
                || self.world.get::<Hidden>(id).is_some()
                || projectiles.contains(&id)
            {
                continue;
            }
            let Some(transform) = self.world.get::<Transform>(id) else {
                continue;
            };
            let config = self.footsteps.configs.get(id);
            let walks = is_walker(
                Some(id) == player,
                self.character_entities.contains(&id),
                self.entity_is_npc_for(id),
                self.save_registry
                    .meta
                    .get(&id)
                    .and_then(|meta| meta.entity_category.as_deref()),
                self.entity_attachments.contains_key(&id),
                config.map(|config| config.enabled),
            );
            if !walks {
                // Forget the stride so it does not resume from a stale position.
                self.footsteps.entities.remove(&id);
                continue;
            }
            let position = if Some(id) == player {
                self.play_character_feet_position()
            } else {
                transform.position
            };
            let state = self.footsteps.entities.entry(id).or_default();
            let Some(previous) = state.last_position.replace(position.to_array()) else {
                continue;
            };
            let previous = Vec3::from_array(previous);
            let delta = position - previous;
            let horizontal = (delta.x * delta.x + delta.z * delta.z).sqrt();
            if horizontal <= f32::EPSILON {
                continue;
            }
            let vertical = delta.y.abs();
            if horizontal > MAX_STEP_JUMP || horizontal / dt > MAX_WALK_SPEED {
                state.travel = 0.0;
                continue;
            }
            if Some(id) == player {
                if !self.play_character_motion.on_floor && self.play_character_motion.air_time > 0.1
                {
                    state.travel = 0.0;
                    continue;
                }
            } else if vertical > horizontal * 1.5 + 0.1 {
                // Jumping or falling: only horizontal travel makes a step.
                continue;
            }
            let speed = horizontal / dt;
            if speed < MIN_WALK_SPEED {
                continue;
            }
            state.travel += horizontal;
            if state.travel < stride {
                continue;
            }
            state.travel %= stride;
            let left = state.left_foot;
            state.left_foot = !left;
            let entity_intensity = config.map_or(1.0, |config| config.intensity);
            let side = if left { -1.0 } else { 1.0 } * FOOT_LATERAL_OFFSET;
            let dx = delta.x / horizontal;
            let dz = delta.z / horizontal;
            let foot = Vec3::new(position.x - dz * side, position.y, position.z + dx * side);
            let material = self.footstep_material_at(foot, id);
            let gait = if Some(id) == player && self.play_character_motion.crouching {
                settings.crouch_intensity
            } else if speed > PLAY_CHARACTER_KEYBOARD_SPEED * RUN_SPEED_RATIO {
                settings.run_intensity
            } else {
                1.0
            };
            let intensity = entity_intensity * gait;
            events.push(FootstepEvent {
                entity: id,
                foot: if left {
                    FootstepFoot::Left
                } else {
                    FootstepFoot::Right
                },
                position: foot.to_array(),
                material,
                speed,
                intensity,
            });
        }
        for event in events {
            let commands = self.script_engine.run_scene_footstep_event(&event);
            if !commands.is_empty() {
                self.apply_script_commands(commands);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_splat(pixel: [u8; 4], forest: u8) -> (Vec<u8>, Vec<u8>) {
        let mut splat = Vec::with_capacity(16);
        let mut trees = Vec::with_capacity(16);
        for _ in 0..4 {
            splat.extend_from_slice(&pixel);
            trees.extend_from_slice(&[forest, 0, 0, 0]);
        }
        (splat, trees)
    }

    #[test]
    fn grass_sand_snow_rock_and_forest_weights_map_to_their_material() {
        for (pixel, forest, expected) in [
            ([255, 0, 0, 0], 0, FootstepMaterial::Grass),
            ([0, 255, 0, 0], 0, FootstepMaterial::Rock),
            ([0, 0, 255, 0], 0, FootstepMaterial::Sand),
            ([0, 0, 0, 255], 0, FootstepMaterial::Snow),
            ([0, 0, 0, 0], 255, FootstepMaterial::Forest),
            ([0, 0, 0, 0], 0, FootstepMaterial::Mud),
        ] {
            let (splat, trees) = solid_splat(pixel, forest);
            let weights = terrain_layer_weights_at(&splat, &trees, 2, 0.5, 0.5, 0.0, 0.0, 1.0)
                .expect("weights");
            assert_eq!(dominant_material(&weights), expected);
        }
    }

    #[test]
    fn slope_splits_grass_into_dirt_and_clay_patches_are_deterministic() {
        let (splat, trees) = solid_splat([255, 0, 0, 0], 0);
        // A steep wall turns grass into dirt.
        let steep =
            terrain_layer_weights_at(&splat, &trees, 2, 0.5, 0.5, 0.0, 0.0, 0.5).expect("weights");
        assert_eq!(dominant_material(&steep), FootstepMaterial::Dirt);
        // Flat ground stays grass unless a clay patch covers it.
        let flat =
            terrain_layer_weights_at(&splat, &trees, 2, 0.5, 0.5, 0.0, 0.0, 1.0).expect("weights");
        assert_eq!(dominant_material(&flat), FootstepMaterial::Grass);
        let mut found_clay = false;
        for i in 0..2000 {
            let x = i as f32 * 0.37;
            let weights = terrain_layer_weights_at(&splat, &trees, 2, 0.5, 0.5, x, x * 0.5, 1.0)
                .expect("weights");
            if dominant_material(&weights) == FootstepMaterial::Clay {
                found_clay = true;
                break;
            }
        }
        assert!(found_clay);
    }

    #[test]
    fn empty_columns_have_no_weights_and_zero_pixels_are_mud() {
        assert!(terrain_layer_weights_at(&[], &[], 2, 0.5, 0.5, 0.0, 0.0, 1.0).is_none());
        let (splat, trees) = solid_splat([0, 0, 0, 0], 0);
        let weights =
            terrain_layer_weights_at(&splat, &trees, 2, 0.5, 0.5, 0.0, 0.0, 1.0).expect("weights");
        assert_eq!(dominant_material(&weights), FootstepMaterial::Mud);
    }

    #[test]
    fn only_a_terrain_chunk_underfoot_uses_the_terrain_blend() {
        assert_eq!(
            terrain_underfoot(Some((Some("TerrainChunk"), 0.8))),
            Some(0.8)
        );
        assert_eq!(terrain_underfoot(Some((Some("Bridge"), 1.0))), None);
        // The world bounds floor belongs to no entity.
        assert_eq!(terrain_underfoot(Some((None, 1.0))), None);
        assert_eq!(terrain_underfoot(None), None);
    }

    #[test]
    fn every_builtin_footstep_ogg_decodes() {
        let mut count = 0;
        for sound in BuiltInSound::ALL {
            let BuiltInAudio::Ogg(bytes) = sound.audio() else {
                continue;
            };
            let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes))
                .unwrap_or_else(|error| panic!("{}: {error}", sound.id()));
            let samples = decoder.take(64).count();
            assert!(samples > 0, "{} has no samples", sound.id());
            count += 1;
        }
        assert_eq!(count, 38);
    }

    #[test]
    fn only_walkers_and_opted_in_entities_step() {
        let prop = |attached, configured| {
            is_walker(false, false, false, Some("object"), attached, configured)
        };
        assert!(!prop(false, None));
        assert!(prop(false, Some(true)));
        assert!(!prop(true, Some(true)));
        assert!(is_walker(true, false, false, None, false, None));
        assert!(is_walker(false, true, false, None, false, None));
        assert!(is_walker(false, false, true, None, false, None));
        assert!(is_walker(false, false, false, Some("animal"), false, None));
        assert!(!is_walker(false, false, false, Some("weapon"), false, None));
        assert!(!is_walker(true, true, false, None, true, None));
        assert!(!is_walker(true, true, false, None, false, Some(false)));
    }

    #[test]
    fn edit_configs_survive_play_and_play_configs_do_not_leak() {
        let config = |intensity| FootstepEntityConfig {
            enabled: true,
            intensity,
        };
        let mut runtime = FootstepsRuntime::default();
        runtime.configs.set(1, config(0.5), false);
        runtime.reset_entities();
        assert_eq!(runtime.configs.get(1), Some(config(0.5)));
        runtime.configs.set(1, config(2.0), true);
        runtime.configs.set(2, config(1.5), true);
        assert_eq!(runtime.configs.get(1), Some(config(2.0)));
        runtime.reset_play();
        assert_eq!(runtime.configs.get(1), Some(config(0.5)));
        assert_eq!(runtime.configs.get(2), None);
        runtime.reset_scene();
        assert_eq!(runtime.configs.get(1), None);
    }

    #[test]
    fn random_pitch_stays_inside_the_spread() {
        let mut runtime = FootstepsRuntime::default();
        let mut seen_low = false;
        let mut seen_high = false;
        for _ in 0..200 {
            let unit = runtime.next_unit();
            assert!((0.0..1.0).contains(&unit));
            let pitch = runtime.settings.pitch_at(unit);
            seen_low |= pitch < 1.0;
            seen_high |= pitch > 1.0;
        }
        assert!(seen_low && seen_high);
    }
}
