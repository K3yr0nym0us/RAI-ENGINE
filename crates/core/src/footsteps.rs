//! Terrain footsteps: the sound assigned to each biome and the adjustable
//! mixing of the steps. Shared by the 3D engine, the editor and Rhai.

use serde::{Deserialize, Serialize};

use crate::ground_blend::BIOME_IDS;

/// Number of biomes the world generator can place a footstep sound on.
pub const BIOME_FOOTSTEP_COUNT: usize = BIOME_IDS.len();

/// Built-in sound each biome uses until the project assigns another one, in
/// [`BIOME_IDS`] order (grassland, forest, snow, desert).
pub const DEFAULT_BIOME_FOOTSTEPS: [&str; BIOME_FOOTSTEP_COUNT] = [
    "footstep_grass_1",
    "footstep_forest_1",
    "footstep_snow_1",
    "footstep_sand_1",
];

/// Built-in sound of the wet mud of rivers and lakes, a surface and not a
/// biome.
pub const DEFAULT_MUD_FOOTSTEP: &str = "footstep_mud_1";

/// Built-in sound played on any surface without a specific footstep assigned.
pub const DEFAULT_FOOTSTEP: &str = "footstep_default_1";

/// Resolves an optional surface/biome sound: empty or missing falls back to
/// [`DEFAULT_FOOTSTEP`] so every surface always plays a step sound.
#[must_use]
pub fn footstep_sound_or_default<'a>(assigned: Option<&'a str>) -> &'a str {
    assigned
        .filter(|sound| !sound.is_empty())
        .unwrap_or(DEFAULT_FOOTSTEP)
}

/// Default footstep sound of every biome, in [`BIOME_IDS`] order.
#[must_use]
pub fn default_biome_footsteps() -> [String; BIOME_FOOTSTEP_COUNT] {
    DEFAULT_BIOME_FOOTSTEPS.map(str::to_string)
}

/// Built-in footstep variant families, in their sound-id order.
const BUILTIN_FOOTSTEP_FAMILIES: [&[&str]; 10] = [
    &[
        "footstep_grass_1",
        "footstep_grass_2",
        "footstep_grass_3",
        "footstep_grass_4",
        "footstep_grass_5",
    ],
    &["footstep_forest_1", "footstep_forest_2"],
    &["footstep_dirt_1", "footstep_dirt_2", "footstep_dirt_3"],
    &[
        "footstep_mud_1",
        "footstep_mud_2",
        "footstep_mud_3",
        "footstep_mud_4",
    ],
    &["footstep_clay_1", "footstep_clay_2", "footstep_clay_3"],
    &[
        "footstep_sand_1",
        "footstep_sand_2",
        "footstep_sand_3",
        "footstep_sand_4",
    ],
    &[
        "footstep_rock_1",
        "footstep_rock_2",
        "footstep_rock_3",
        "footstep_rock_4",
    ],
    &[
        "footstep_snow_1",
        "footstep_snow_2",
        "footstep_snow_3",
        "footstep_snow_4",
        "footstep_snow_5",
    ],
    &["footstep_water_1", "footstep_water_2", "footstep_water_3"],
    &[
        "footstep_default_1",
        "footstep_default_2",
        "footstep_default_3",
        "footstep_default_4",
        "footstep_default_5",
    ],
];

/// Built-in variants sharing the numbered family of `sound` (`footstep_grass_1`
/// expands to grass 1..5). `None` for project sounds or unnumbered sounds.
#[must_use]
pub fn builtin_footstep_variants(sound: &str) -> Option<&'static [&'static str]> {
    BUILTIN_FOOTSTEP_FAMILIES
        .iter()
        .copied()
        .find(|family| family.contains(&sound))
}

/// Sound to play for the biome sound `assigned` given a unit random value in
/// `0..1`: a built-in family chooses one of its variants, while a single
/// project or user-assigned sound plays as assigned.
#[must_use]
pub fn select_footstep_sound(assigned: &str, unit: f32) -> &str {
    let Some(variants) = builtin_footstep_variants(assigned) else {
        return assigned;
    };
    let unit = if unit.is_finite() {
        unit.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let last = variants.len().saturating_sub(1);
    let index = ((unit * variants.len() as f32) as usize).min(last);
    match variants.get(index) {
        Some(&variant) => variant,
        None => assigned,
    }
}

/// Position of a biome id in the editor/project arrays (`BIOME_IDS` order).
#[must_use]
pub fn biome_index(id: &str) -> Option<usize> {
    BIOME_IDS.iter().position(|candidate| *candidate == id)
}

/// Adjustable mix and detection of footsteps. Shared by the editor controls,
/// the project file and the Rhai API.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FootstepSettings {
    /// Master gain of every footstep.
    pub master_volume: f32,
    /// Random pitch spread as a fraction of the base pitch (0 = fixed).
    pub pitch_variation: f32,
    /// Full stride in metres between two steps of the same foot. Two foot
    /// contacts happen per stride, so a sound plays at most every `stride / 2`
    /// (default 1.5 m = 0.75 m); fast movers are also limited in time.
    pub stride: f32,
    /// Distance in metres where the listener stops hearing the step.
    pub max_distance: f32,
    /// Intensity multiplier of running steps.
    pub run_intensity: f32,
    /// Intensity multiplier of crouched steps.
    pub crouch_intensity: f32,
}

impl Default for FootstepSettings {
    fn default() -> Self {
        Self {
            master_volume: 0.25,
            pitch_variation: 0.08,
            stride: 1.5,
            max_distance: 25.0,
            run_intensity: 1.35,
            crouch_intensity: 0.45,
        }
    }
}

impl FootstepSettings {
    pub const MASTER_VOLUME: &'static str = "master_volume";
    pub const PITCH_VARIATION: &'static str = "pitch_variation";
    pub const STRIDE: &'static str = "stride";
    pub const MAX_DISTANCE: &'static str = "max_distance";
    pub const RUN_INTENSITY: &'static str = "run_intensity";
    pub const CROUCH_INTENSITY: &'static str = "crouch_intensity";

    /// Sets a global value by its script key (`master_volume`, `stride`, ...).
    /// Returns `false` for an unknown key.
    pub fn set(&mut self, key: &str, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match key {
            Self::MASTER_VOLUME => self.master_volume = clamp_volume(value),
            Self::PITCH_VARIATION => self.pitch_variation = value.clamp(0.0, 0.5),
            Self::STRIDE => self.stride = value.clamp(0.2, 3.0),
            Self::MAX_DISTANCE => self.max_distance = value.clamp(2.0, 200.0),
            Self::RUN_INTENSITY => self.run_intensity = value.clamp(0.5, 2.0),
            Self::CROUCH_INTENSITY => self.crouch_intensity = value.clamp(0.0, 1.5),
            _ => return false,
        }
        true
    }

    /// Keeps every value inside its valid range; non-finite values return to
    /// their defaults.
    pub fn sanitize(&mut self) {
        let defaults = Self::default();
        let copy = self.clone();
        self.master_volume = clamp_volume(copy.master_volume);
        self.pitch_variation = if copy.pitch_variation.is_finite() {
            copy.pitch_variation.clamp(0.0, 0.5)
        } else {
            defaults.pitch_variation
        };
        self.stride = finite_or(copy.stride, defaults.stride).clamp(0.2, 3.0);
        self.max_distance = finite_or(copy.max_distance, defaults.max_distance).clamp(2.0, 200.0);
        self.run_intensity = finite_or(copy.run_intensity, defaults.run_intensity).clamp(0.5, 2.0);
        self.crouch_intensity =
            finite_or(copy.crouch_intensity, defaults.crouch_intensity).clamp(0.0, 1.5);
    }

    /// Pitch for a random value in `0..1`: `1 ± pitch_variation`.
    #[must_use]
    pub fn pitch_at(&self, unit: f32) -> f32 {
        let unit = if unit.is_finite() {
            unit.clamp(0.0, 1.0)
        } else {
            0.5
        };
        (1.0 + (unit * 2.0 - 1.0) * self.pitch_variation.clamp(0.0, 0.5)).clamp(0.5, 1.5)
    }

    /// Rhai map returned by `engine.footstep_settings()`.
    #[must_use]
    pub fn rhai_map(&self) -> rhai::Map {
        let mut map = rhai::Map::new();
        map.insert(
            Self::MASTER_VOLUME.into(),
            rhai::Dynamic::from(f64::from(self.master_volume)),
        );
        map.insert(
            Self::PITCH_VARIATION.into(),
            rhai::Dynamic::from(f64::from(self.pitch_variation)),
        );
        map.insert(
            Self::STRIDE.into(),
            rhai::Dynamic::from(f64::from(self.stride)),
        );
        map.insert(
            Self::MAX_DISTANCE.into(),
            rhai::Dynamic::from(f64::from(self.max_distance)),
        );
        map.insert(
            Self::RUN_INTENSITY.into(),
            rhai::Dynamic::from(f64::from(self.run_intensity)),
        );
        map.insert(
            Self::CROUCH_INTENSITY.into(),
            rhai::Dynamic::from(f64::from(self.crouch_intensity)),
        );
        map
    }
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Linear gain a footstep may use: `0..=2`, non-finite becomes `1`.
#[must_use]
pub fn clamp_volume(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 2.0)
    } else {
        1.0
    }
}

/// Per-entity footstep configuration: enabled, intensity multiplier and its
/// last tracked position. Engine-side.
#[derive(Clone, Copy, Debug)]
pub struct FootstepEntityState {
    pub enabled: bool,
    pub intensity: f32,
    pub last_position: Option<[f32; 3]>,
    pub travel: f32,
    /// Seconds left before this entity may sound another step.
    pub cooldown: f32,
    pub left_foot: bool,
}

impl Default for FootstepEntityState {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 1.0,
            last_position: None,
            travel: 0.0,
            cooldown: 0.0,
            left_foot: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_cover_every_biome_with_builtin_sounds() {
        let defaults = default_biome_footsteps();
        assert_eq!(defaults.len(), BIOME_IDS.len());
        for (sound, biome) in defaults.iter().zip(BIOME_IDS) {
            assert!(!sound.is_empty(), "{biome}");
            assert!(
                crate::built_in_sounds::BuiltInSound::from_id(sound).is_some(),
                "{biome}: {sound}"
            );
        }
    }

    #[test]
    fn default_footstep_fills_missing_or_empty_assignments() {
        assert_eq!(footstep_sound_or_default(None), DEFAULT_FOOTSTEP);
        assert_eq!(footstep_sound_or_default(Some("")), DEFAULT_FOOTSTEP);
        assert_eq!(footstep_sound_or_default(Some("snd_sand")), "snd_sand");
        assert!(
            crate::built_in_sounds::BuiltInSound::from_id(DEFAULT_FOOTSTEP).is_some(),
            "{DEFAULT_FOOTSTEP}"
        );
        let family = builtin_footstep_variants(DEFAULT_FOOTSTEP).expect("default family");
        assert!(family.len() > 1);
    }

    #[test]
    fn builtin_footstep_families_expand_defaults_and_numbered_variants() {
        for family in BUILTIN_FOOTSTEP_FAMILIES {
            for sound in family {
                assert!(
                    crate::built_in_sounds::BuiltInSound::from_id(sound).is_some(),
                    "{sound}"
                );
                assert_eq!(builtin_footstep_variants(sound), Some(family), "{sound}");
            }
        }
        assert_eq!(
            builtin_footstep_variants("footstep_dirt_2").map(|family| family.len()),
            Some(3)
        );
        assert!(builtin_footstep_variants("footstep_grass").is_none());
        assert!(builtin_footstep_variants("snd_sand").is_none());
    }

    #[test]
    fn selecting_footstep_sound_randomizes_built_in_families_only() {
        assert!(builtin_footstep_variants(DEFAULT_MUD_FOOTSTEP).is_some());
        for sound in default_biome_footsteps() {
            let variants = builtin_footstep_variants(&sound).expect("default family");
            assert!(variants.len() > 1, "{sound}");
            let mut seen = std::collections::HashSet::new();
            for step in 0..32 {
                let unit = step as f32 / 32.0;
                let picked = select_footstep_sound(&sound, unit);
                assert!(variants.contains(&picked), "{sound}: {picked}");
                seen.insert(picked);
            }
            assert_eq!(seen.len(), variants.len(), "{sound}");
            assert_eq!(select_footstep_sound(&sound, f32::NAN), variants[0]);
        }
        for unit in [0.0, 0.25, 0.5, 1.0, f32::NAN] {
            assert_eq!(select_footstep_sound("snd_sand", unit), "snd_sand");
        }
    }

    #[test]
    fn settings_sanitize_and_set_by_key() {
        let mut settings = FootstepSettings::default();
        assert!(settings.set("stride", 99.0));
        assert!((settings.stride - 3.0).abs() < 1e-6);
        assert!(settings.set("pitch_variation", -1.0));
        assert!(settings.pitch_variation.abs() < 1e-6);
        assert!(!settings.set("volume.grass", 1.0));
        assert!(!settings.set("unknown", 1.0));
        assert!(!settings.set("max_distance", f32::NAN));
    }

    #[test]
    fn pitch_spread_stays_around_one() {
        let settings = FootstepSettings {
            pitch_variation: 0.1,
            ..Default::default()
        };
        assert!((settings.pitch_at(0.0) - 0.9).abs() < 1e-6);
        assert!((settings.pitch_at(0.5) - 1.0).abs() < 1e-6);
        assert!((settings.pitch_at(1.0) - 1.1).abs() < 1e-6);
        assert_eq!(settings.pitch_at(f32::NAN), 1.0);
    }

    #[test]
    fn settings_map_has_only_generic_values() {
        let map = FootstepSettings::default().rhai_map();
        assert!(map.contains_key("master_volume"));
        assert!(map.contains_key("stride"));
        assert!(!map.contains_key("volumes"));
        assert_eq!(map.len(), 6);
    }
}
