//! Terrain footsteps: surface materials, adjustable mixing and the event the
//! scene script receives. Shared by the 3D engine, the editor and Rhai.

use serde::{Deserialize, Serialize};

/// Surface a foot lands on: the eight terrain layers of the world generator
/// plus shallow water and the default floor when there is no terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FootstepMaterial {
    Grass,
    Forest,
    Dirt,
    Mud,
    Clay,
    Sand,
    Rock,
    Snow,
    Water,
    Default,
}

impl FootstepMaterial {
    pub const ALL: [Self; 10] = [
        Self::Grass,
        Self::Forest,
        Self::Dirt,
        Self::Mud,
        Self::Clay,
        Self::Sand,
        Self::Rock,
        Self::Snow,
        Self::Water,
        Self::Default,
    ];

    /// Stable id used in scripts, the project file and events.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Grass => "grass",
            Self::Forest => "forest",
            Self::Dirt => "dirt",
            Self::Mud => "mud",
            Self::Clay => "clay",
            Self::Sand => "sand",
            Self::Rock => "rock",
            Self::Snow => "snow",
            Self::Water => "water",
            Self::Default => "default",
        }
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|material| material.id() == id)
    }

    /// English label, translated by the editor.
    #[must_use]
    pub const fn name_key(self) -> &'static str {
        match self {
            Self::Grass => "Grass",
            Self::Forest => "Forest floor",
            Self::Dirt => "Dirt",
            Self::Mud => "Mud",
            Self::Clay => "Clay",
            Self::Sand => "Sand",
            Self::Rock => "Rock",
            Self::Snow => "Snow",
            Self::Water => "Shallow water",
            Self::Default => "Default floor",
        }
    }

    /// Material of a terrain shader layer, in `TERRAIN_LAYERS` order.
    #[must_use]
    pub const fn from_terrain_layer(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Grass),
            1 => Some(Self::Dirt),
            2 => Some(Self::Clay),
            3 => Some(Self::Sand),
            4 => Some(Self::Rock),
            5 => Some(Self::Snow),
            6 => Some(Self::Mud),
            7 => Some(Self::Forest),
            _ => None,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Grass => 0,
            Self::Forest => 1,
            Self::Dirt => 2,
            Self::Mud => 3,
            Self::Clay => 4,
            Self::Sand => 5,
            Self::Rock => 6,
            Self::Snow => 7,
            Self::Water => 8,
            Self::Default => 9,
        }
    }
}

/// Which foot made the step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FootstepFoot {
    Left,
    Right,
}

impl FootstepFoot {
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// One detected step, delivered to the scene script as `on_footstep(event)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootstepEvent {
    pub entity: u32,
    pub foot: FootstepFoot,
    /// World position of the foot on the ground.
    pub position: [f32; 3],
    pub material: FootstepMaterial,
    /// Horizontal speed in metres per second.
    pub speed: f32,
    /// Volume passed to `engine.play_footstep`: entity intensity times the
    /// run or crouch modulation of the step.
    pub intensity: f32,
}

impl FootstepEvent {
    /// Rhai map exposed to scripts.
    #[must_use]
    pub fn rhai_map(&self) -> rhai::Map {
        let mut map = rhai::Map::new();
        map.insert("entity".into(), rhai::Dynamic::from(self.entity as i64));
        map.insert("foot".into(), rhai::Dynamic::from(self.foot.id()));
        map.insert(
            "position".into(),
            rhai::Dynamic::from(self.position.map(f64::from).to_vec()),
        );
        map.insert("x".into(), rhai::Dynamic::from(f64::from(self.position[0])));
        map.insert("y".into(), rhai::Dynamic::from(f64::from(self.position[1])));
        map.insert("z".into(), rhai::Dynamic::from(f64::from(self.position[2])));
        map.insert("material".into(), rhai::Dynamic::from(self.material.id()));
        map.insert("speed".into(), rhai::Dynamic::from(f64::from(self.speed)));
        map.insert(
            "intensity".into(),
            rhai::Dynamic::from(f64::from(self.intensity)),
        );
        map
    }
}

/// Adjustable mix and detection of footsteps. Shared by the editor controls,
/// the project file and the Rhai API.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FootstepSettings {
    /// Master gain of every footstep.
    pub master_volume: f32,
    /// Gain per material, indexed by [`FootstepMaterial::index`].
    pub volumes: [f32; FootstepMaterial::ALL.len()],
    /// Random pitch spread as a fraction of the base pitch (0 = fixed).
    pub pitch_variation: f32,
    /// Distance in metres between two steps of the same foot.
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
            master_volume: 0.8,
            volumes: [1.0; FootstepMaterial::ALL.len()],
            pitch_variation: 0.08,
            stride: 0.75,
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

    #[must_use]
    pub fn volume(&self, material: FootstepMaterial) -> f32 {
        self.volumes.get(material.index()).copied().unwrap_or(1.0)
    }

    /// Sets a material volume by material id.
    pub fn set_material_volume(&mut self, material: &str, value: f32) -> bool {
        let Some(material) = FootstepMaterial::from_id(material) else {
            return false;
        };
        if let Some(slot) = self.volumes.get_mut(material.index()) {
            *slot = clamp_volume(value);
            return true;
        }
        false
    }

    /// Sets a global value by its script key (`master_volume`, `stride`,
    /// `volume.<material>`, ...). Returns `false` for an unknown key.
    pub fn set(&mut self, key: &str, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        if let Some(material) = key.strip_prefix("volume.") {
            return self.set_material_volume(material, value);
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
        for material in FootstepMaterial::ALL {
            let value = copy.volume(material);
            self.set_material_volume(
                material.id(),
                if value.is_finite() {
                    value
                } else {
                    defaults.volume(material)
                },
            );
        }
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
        let mut volumes = rhai::Map::new();
        for material in FootstepMaterial::ALL {
            volumes.insert(
                material.id().into(),
                rhai::Dynamic::from(f64::from(self.volume(material))),
            );
        }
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
        map.insert("volumes".into(), rhai::Dynamic::from(volumes));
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
    pub left_foot: bool,
}

impl Default for FootstepEntityState {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 1.0,
            last_position: None,
            travel: 0.0,
            left_foot: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materials_round_trip_ids_and_cover_every_index() {
        let mut seen = std::collections::HashSet::new();
        for material in FootstepMaterial::ALL {
            assert_eq!(FootstepMaterial::from_id(material.id()), Some(material));
            assert!(seen.insert(material.index()), "{material:?}");
            assert!(material.index() < FootstepMaterial::ALL.len());
        }
        assert_eq!(
            FootstepMaterial::from_terrain_layer(7),
            Some(FootstepMaterial::Forest)
        );
        assert_eq!(FootstepMaterial::from_terrain_layer(8), None);
    }

    #[test]
    fn settings_sanitize_and_set_by_key() {
        let mut settings = FootstepSettings::default();
        assert!(settings.set("volume.grass", 0.25));
        assert!((settings.volume(FootstepMaterial::Grass) - 0.25).abs() < 1e-6);
        assert!(settings.set("stride", 99.0));
        assert!((settings.stride - 3.0).abs() < 1e-6);
        assert!(settings.set("pitch_variation", -1.0));
        assert!(settings.pitch_variation.abs() < 1e-6);
        assert!(!settings.set("volume.nope", 1.0));
        assert!(!settings.set("unknown", 1.0));
        assert!(settings.set("max_distance", f32::NAN) == false);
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
    fn event_exposes_every_field_to_rhai() {
        let event = FootstepEvent {
            entity: 7,
            foot: FootstepFoot::Left,
            position: [1.0, 2.0, 3.0],
            material: FootstepMaterial::Mud,
            speed: 3.5,
            intensity: 0.8,
        };
        let map = event.rhai_map();
        assert!(map.contains_key("entity"));
        assert_eq!(map["material"].clone().cast::<String>(), "mud");
        assert_eq!(map["foot"].clone().cast::<String>(), "left");
        assert_eq!(map.len(), 9);
    }
}
