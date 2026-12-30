//! Terrain footsteps: detects steps of moving entities, looks up the surface
//! (snow or mud) or else the biome under each foot and plays its sound.
//! Mixing settings and per-biome sounds are shared with the editor and Rhai.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use rai_engine_core::built_in_sounds::{BuiltInAudio, BuiltInSound};
use rai_engine_core::footsteps::{
    BIOME_FOOTSTEP_COUNT, DEFAULT_MUD_FOOTSTEP, FootstepEntityState, FootstepSettings, biome_index,
    clamp_volume, default_biome_footsteps, footstep_sound_or_default, select_footstep_sound,
};
use rai_engine_core::player_ui::game_menu::{GameMenuHost, MenuClip};

use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_KEYBOARD_SPEED;
use crate::engine3d::config_3d::worldgen::surface::{Surface, SurfaceColumn};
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
/// Foot contacts per stride (one for each foot).
const CONTACTS_PER_STRIDE: f32 = 2.0;
/// Minimum seconds between two step sounds of one entity (human cadence).
const MIN_WALK_STEP_PERIOD: f32 = 0.5;
const MIN_RUN_STEP_PERIOD: f32 = 0.35;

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

    /// Entities with a configuration, possibly repeated.
    pub fn ids(&self) -> impl Iterator<Item = u32> {
        self.edit.keys().chain(self.play.keys()).copied()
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

/// Footstep runtime of the 3D engine: settings, per-biome sounds, per-entity
/// state, decoded footstep clips and the pitch random generator.
pub struct FootstepsRuntime {
    pub settings: FootstepSettings,
    /// Sound id per biome, in `rai_engine_core::ground_blend::BIOME_IDS`
    /// order (grassland, forest, snow, desert); empty = default footstep.
    pub biome_sounds: [String; BIOME_FOOTSTEP_COUNT],
    /// Sound id of the mud of rivers and lakes; empty = default footstep.
    pub mud_sound: String,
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
            biome_sounds: default_biome_footsteps(),
            mud_sound: DEFAULT_MUD_FOOTSTEP.to_string(),
            entities: HashMap::new(),
            configs: FootstepEntityConfigs::default(),
            clips: HashMap::new(),
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl FootstepsRuntime {
    /// Forgets tracked entities, per-run configurations and decoded clips when
    /// play stops; settings, edit-time configurations and biome sounds stay.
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

    /// Next pitch for one footstep from the current settings.
    pub fn next_pitch(&mut self) -> f32 {
        let unit = self.next_unit();
        self.settings.pitch_at(unit)
    }

    /// Sound to play for the assigned biome sound on the next footstep:
    /// built-in families pick a random variant; single sounds stay assigned.
    pub fn next_footstep_sound(&mut self, assigned: &str) -> String {
        let unit = self.next_unit();
        select_footstep_sound(assigned, unit).to_string()
    }
}

/// Distance between two consecutive foot contacts: one half of a stride
/// (0.75 m with the default 1.5 m stride).
fn step_interval(stride: f32) -> f32 {
    stride / CONTACTS_PER_STRIDE
}

/// Advances one entity's odometer by `horizontal` metres and records every
/// foot contact crossed as `(offset from the start of the move, left foot)`.
fn advance_footsteps(
    state: &mut FootstepEntityState,
    horizontal: f32,
    stride: f32,
    out: &mut Vec<(f32, bool)>,
) {
    out.clear();
    let interval = step_interval(stride);
    if !interval.is_finite() || interval <= 0.0 || !horizontal.is_finite() || horizontal <= 0.0 {
        return;
    }
    let previous_travel =
        if state.travel.is_finite() && state.travel >= 0.0 && state.travel < interval {
            state.travel
        } else {
            state.travel = 0.0;
            0.0
        };
    let total = previous_travel + horizontal;
    let mut contact_at = interval - previous_travel;
    while contact_at <= horizontal {
        let left = state.left_foot;
        state.left_foot = !left;
        out.push((contact_at, left));
        contact_at += interval;
    }
    state.travel = total % interval;
}

/// Keeps at most one of the distance contacts, and none while the entity is
/// still inside the period of its previous step. Feet alternate per step heard.
fn limit_cadence(state: &mut FootstepEntityState, period: f32, contacts: &mut Vec<(f32, bool)>) {
    let Some(&(_, first_left)) = contacts.first() else {
        return;
    };
    if state.cooldown > 0.0 {
        contacts.clear();
        state.left_foot = first_left;
    } else {
        contacts.truncate(1);
        state.left_foot = !first_left;
        state.cooldown = period;
    }
}

fn column_at(foot: Vec3, cell: f32, scene_offset: Vec3) -> Option<(i32, i32)> {
    if !cell.is_finite() || cell <= 0.0 {
        return None;
    }
    let rel = foot - scene_offset;
    Some(((rel.x / cell).floor() as i32, (rel.z / cell).floor() as i32))
}

/// Biome id of the generated column under `foot` (`None` when no worldgen
/// column exists there, e.g. editor or non-generated scenes).
#[must_use]
pub fn biome_at(
    columns: &HashMap<(i32, i32), u8>,
    cell: f32,
    scene_offset: Vec3,
    foot: Vec3,
) -> Option<&'static str> {
    let (col_x, col_z) = column_at(foot, cell, scene_offset)?;
    let index = usize::from(*columns.get(&(col_x, col_z))?);
    rai_plugin_api::worldgen::BIOME_NAMES.get(index).copied()
}

/// Snow or mud under `foot` in the generated world.
#[must_use]
pub fn surface_at(
    columns: &HashMap<(i32, i32), SurfaceColumn>,
    cell: f32,
    scene_offset: Vec3,
    foot: Vec3,
) -> Option<Surface> {
    let column = column_at(foot, cell, scene_offset)?;
    let rel = foot - scene_offset;
    let inside = |v: f32, index: i32| v / cell - index as f32;
    columns
        .get(&column)?
        .at(inside(rel.x, column.0), inside(rel.z, column.1))
}

/// Sound id for the biome under `foot`; empty or missing biome/sound falls
/// back to the default footstep sound.
#[must_use]
pub fn sound_at<'a>(
    columns: &HashMap<(i32, i32), u8>,
    sounds: &'a [String; BIOME_FOOTSTEP_COUNT],
    cell: f32,
    scene_offset: Vec3,
    foot: Vec3,
) -> &'a str {
    let assigned = biome_at(columns, cell, scene_offset, foot)
        .and_then(biome_index)
        .and_then(|index| sounds.get(index))
        .map(String::as_str);
    footstep_sound_or_default(assigned)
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

    /// Replaces the per-biome footstep sounds (in `BIOME_IDS` order).
    pub fn set_biome_footsteps(&mut self, sounds: [String; BIOME_FOOTSTEP_COUNT]) {
        self.footsteps.biome_sounds = sounds.map(|sound| sound.trim().to_string());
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

    /// Plays a footstep sound at a foot: its gain is the master volume times
    /// `volume`, its pitch is randomized inside the configured spread and it
    /// becomes inaudible past `max_distance`.
    pub fn play_footstep_sound(&mut self, sound: &str, position: [f32; 3], volume: f32) {
        let settings = self.footsteps.settings.clone();
        let volume = clamp_volume(volume);
        let gain = settings.master_volume * volume;
        if gain <= 0.001 {
            return;
        }
        let Some(clip) = self.footstep_clip(sound) else {
            log::warn!("[footstep] sonido desconocido: {sound}");
            return;
        };
        let pitch = self.footsteps.next_pitch();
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

    /// Biome id under `foot` in the generated world.
    #[must_use]
    pub fn footstep_biome_at(&self, foot: Vec3) -> Option<&'static str> {
        if self.footstep_surface_at(foot) == Some(Surface::Snow) {
            return Some("snow");
        }
        biome_at(
            &self.worldgen.biome_columns,
            self.worldgen.chunk_cell,
            self.worldgen.scene_offset,
            foot,
        )
    }

    fn footstep_surface_at(&self, foot: Vec3) -> Option<Surface> {
        surface_at(
            &self.worldgen.surface_columns,
            self.worldgen.chunk_cell,
            self.worldgen.scene_offset,
            foot,
        )
    }

    /// Sound id of the surface or else the biome under `foot`; always has the
    /// default footstep sound when no specific sound is assigned.
    #[must_use]
    pub fn footstep_sound_at(&self, foot: Vec3) -> &str {
        match self.footstep_surface_at(foot) {
            Some(Surface::Mud) => {
                footstep_sound_or_default(Some(self.footsteps.mud_sound.as_str()))
            }
            Some(Surface::Snow) => {
                let assigned = biome_index("snow")
                    .and_then(|index| self.footsteps.biome_sounds.get(index))
                    .map(String::as_str);
                footstep_sound_or_default(assigned)
            }
            None => sound_at(
                &self.worldgen.biome_columns,
                &self.footsteps.biome_sounds,
                self.worldgen.chunk_cell,
                self.worldgen.scene_offset,
                foot,
            ),
        }
    }

    /// Every entity [`is_walker`] may accept, without walking the whole scene.
    fn footstep_candidates(&self) -> HashSet<u32> {
        let mut ids: HashSet<u32> = self
            .save_registry
            .meta
            .walker_ids()
            .iter()
            .copied()
            .collect();
        ids.extend(self.play_character_entity);
        ids.extend(self.character_entities.iter().copied());
        ids.extend(self.entity_is_npc.keys().copied());
        ids.extend(self.footsteps.configs.ids());
        ids
    }

    /// Detects footsteps of every walking entity once per play frame and plays
    /// the sound of the biome under each foot.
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
        self.footsteps
            .entities
            .retain(|&id, _| self.world.get::<Transform>(id).is_some());
        let ids = self.footstep_candidates();
        let projectiles: HashSet<u32> = self
            .active_projectiles
            .iter()
            .map(|projectile| projectile.entity_id)
            .collect();
        let player = self.play_character_entity;
        let mut steps: Vec<(String, [f32; 3], f32)> = Vec::new();
        let mut contacts = Vec::new();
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
            let (previous, delta, horizontal, speed) = {
                let state = self.footsteps.entities.entry(id).or_default();
                state.cooldown = (state.cooldown - dt).max(0.0);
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
                    if !self.play_character_motion.on_floor
                        && self.play_character_motion.air_time > 0.1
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
                advance_footsteps(state, horizontal, stride, &mut contacts);
                let period = if speed > PLAY_CHARACTER_KEYBOARD_SPEED * RUN_SPEED_RATIO {
                    MIN_RUN_STEP_PERIOD
                } else {
                    MIN_WALK_STEP_PERIOD
                };
                limit_cadence(state, period, &mut contacts);
                (previous, delta, horizontal, speed)
            };
            if contacts.is_empty() {
                continue;
            }
            let entity_intensity = config.map_or(1.0, |config| config.intensity);
            let gait = if Some(id) == player && self.play_character_motion.crouching {
                settings.crouch_intensity
            } else if speed > PLAY_CHARACTER_KEYBOARD_SPEED * RUN_SPEED_RATIO {
                settings.run_intensity
            } else {
                1.0
            };
            let dx = delta.x / horizontal;
            let dz = delta.z / horizontal;
            for (offset, left) in &contacts {
                let along = (offset / horizontal).clamp(0.0, 1.0);
                let contact = previous + delta * along;
                let side = if *left { -1.0 } else { 1.0 } * FOOT_LATERAL_OFFSET;
                let foot = Vec3::new(contact.x - dz * side, contact.y, contact.z + dx * side);
                let assigned = self.footstep_sound_at(foot).to_string();
                let sound = self.footsteps.next_footstep_sound(&assigned);
                steps.push((sound, foot.to_array(), entity_intensity * gait));
            }
        }
        for (sound, position, intensity) in steps {
            self.play_footstep_sound(&sound, position, intensity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::footsteps::DEFAULT_FOOTSTEP;

    fn columns(entries: &[((i32, i32), u8)]) -> HashMap<(i32, i32), u8> {
        entries.iter().copied().collect()
    }

    fn sounds() -> [String; BIOME_FOOTSTEP_COUNT] {
        default_biome_footsteps()
    }

    #[test]
    fn footstep_sound_maps_column_biome_to_its_project_sound() {
        let cell = 32.0;
        let offset = Vec3::new(100.0, 0.0, -50.0);
        // Plugin canonical index: 0 grassland, 1 forest, 2 desert, 3 snow.
        let map = columns(&[((2, 1), 2)]);
        let foot = offset + Vec3::new(2.5 * cell, 5.0, 1.5 * cell);
        assert_eq!(biome_at(&map, cell, offset, foot), Some("desert"));
        let mut assigned = sounds();
        assigned[biome_index("desert").unwrap()] = "snd_sand".to_string();
        assert_eq!(sound_at(&map, &assigned, cell, offset, foot), "snd_sand");
    }

    #[test]
    fn footstep_lookup_falls_back_to_default_without_biome_or_sound() {
        let map = columns(&[((0, 0), 3)]);
        let foot = Vec3::new(4.0, 0.0, 4.0);
        assert_eq!(biome_at(&map, 32.0, Vec3::ZERO, foot), Some("snow"));
        let mut assigned = sounds();
        assigned[biome_index("snow").unwrap()].clear();
        assert_eq!(
            sound_at(&map, &assigned, 32.0, Vec3::ZERO, foot),
            DEFAULT_FOOTSTEP
        );
        // No generated world (editor or non-generated scene) and no column.
        assert_eq!(biome_at(&map, 0.0, Vec3::ZERO, foot), None);
        assert_eq!(
            sound_at(&map, &assigned, 32.0, Vec3::ZERO, Vec3::new(40.0, 0.0, 4.0)),
            DEFAULT_FOOTSTEP
        );
        // Out-of-range biome byte from a plugin is ignored.
        let bad = columns(&[((0, 0), 9)]);
        assert_eq!(biome_at(&bad, 32.0, Vec3::ZERO, foot), None);
        assert_eq!(
            sound_at(&bad, &assigned, 32.0, Vec3::ZERO, foot),
            DEFAULT_FOOTSTEP
        );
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
    fn every_walker_and_opted_in_entities_step() {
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

    #[test]
    fn one_step_per_foot_contact_and_feet_alternate() {
        let stride = 0.8;
        let interval = step_interval(stride);
        assert!((interval - 0.4).abs() < 1e-6);
        let mut state = FootstepEntityState::default();
        let mut contacts = Vec::new();
        // Several frames just past three full strides: six contacts in order.
        // The extra frame avoids depending on the rounding of 30 x 0.08.
        let mut distances = Vec::new();
        let frame = 0.08;
        let mut travelled = 0.0;
        for _ in 0..31 {
            advance_footsteps(&mut state, frame, stride, &mut contacts);
            for (offset, left) in contacts.drain(..) {
                distances.push((travelled + offset, left));
            }
            travelled += frame;
        }
        assert_eq!(distances.len(), 6);
        for (index, (distance, left)) in distances.iter().enumerate() {
            let expected = interval * (index + 1) as f32;
            assert!((distance - expected).abs() < 1e-4, "contact {index}");
            assert_eq!(*left, index.is_multiple_of(2), "foot at contact {index}");
        }
        // A single long frame still catches every contact and keeps its leftover.
        let mut state = FootstepEntityState::default();
        advance_footsteps(&mut state, stride * 3.0, stride, &mut contacts);
        assert_eq!(contacts.len(), 6);
        assert!(state.travel.abs() < 1e-6);
        let mut long_frame = Vec::new();
        advance_footsteps(&mut state, interval * 1.5, stride, &mut long_frame);
        assert_eq!(long_frame.len(), 1);
        assert!((long_frame[0].0 - interval).abs() < 1e-5);
        assert!(long_frame[0].1);
        assert!((state.travel - interval * 0.5).abs() < 1e-5);
        // Shrinking the stride mid-run does not yield a negative contact offset.
        let mut state = FootstepEntityState {
            travel: 1.2,
            ..Default::default()
        };
        advance_footsteps(&mut state, 0.05, 0.4, &mut contacts);
        assert!(contacts.iter().all(|(offset, _)| *offset >= 0.0));
    }

    #[test]
    fn automatic_footsteps_use_family_variants_and_pitch_spread() {
        let mut runtime = FootstepsRuntime::default();
        runtime.settings.pitch_variation = 0.1;
        let mut seen_sounds = HashSet::new();
        let mut seen_low_pitch = false;
        let mut seen_high_pitch = false;
        for _ in 0..64 {
            let sound = runtime.next_footstep_sound("footstep_grass_1");
            assert!(sound.starts_with("footstep_grass_"), "{sound}");
            seen_sounds.insert(sound);
            let pitch = runtime.next_pitch();
            assert!(
                (0.9_f32 - 1e-6..=1.1_f32 + 1e-6).contains(&pitch),
                "{pitch}"
            );
            seen_low_pitch |= pitch < 1.0;
            seen_high_pitch |= pitch > 1.0;
        }
        assert_eq!(seen_sounds.len(), 5);
        assert!(seen_low_pitch && seen_high_pitch);
        assert_eq!(runtime.next_footstep_sound("snd_sand"), "snd_sand");
        runtime.settings.pitch_variation = 0.0;
        for _ in 0..8 {
            assert_eq!(runtime.next_pitch(), 1.0);
        }
    }
}
