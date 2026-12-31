//! Particles, water and weather commands.

use serde::Deserialize;

pub(super) const COMMANDS: &[&str] = &[
    "add_particle_emitter",
    "set_particle_emitter",
    "remove_particle_emitter",
    "clear_particle_emitters",
    "list_particle_emitters",
    "add_water_source",
    "remove_water_source",
    "clear_water",
    "add_mass_water",
    "remove_mass_water",
    "query_water",
    "set_particle_environment",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ParticlesCommand {
    /// Partículas GPU-driven: alta de un emisor con preset del material + overrides.
    AddParticleEmitter {
        /// `fire | smoke | fog | rain | snow | sand | water | light`.
        #[serde(default = "default_particle_material")]
        material: String,
        #[serde(default)]
        position: [f32; 3],
        /// `false` hides the orb, particles, light and shadows but keeps settings.
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        radius: Option<f32>,
        #[serde(default)]
        rate: Option<f32>,
        #[serde(default)]
        max_particles: Option<u32>,
        #[serde(default)]
        velocity: Option<[f32; 3]>,
        #[serde(default)]
        spread: Option<f32>,
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        size_variation: Option<f32>,
        #[serde(default)]
        life: Option<f32>,
        #[serde(default)]
        life_variation: Option<f32>,
        #[serde(default)]
        gravity: Option<f32>,
        #[serde(default)]
        drag: Option<f32>,
        #[serde(default)]
        turbulence: Option<f32>,
        #[serde(default)]
        ground_y: Option<f32>,
        #[serde(default)]
        spin: Option<f32>,
        /// 0 = billboard a cámara, 1 = orientado a velocidad.
        #[serde(default)]
        billboard: Option<u32>,
        /// F4: cohesión de flujo (0–1).
        #[serde(default)]
        cohesion: Option<f32>,
        /// F4: viento horizontal (m/s).
        #[serde(default)]
        wind: Option<[f32; 2]>,
        /// F4: flags granulares.
        #[serde(default)]
        ground_collision: Option<bool>,
        #[serde(default)]
        accumulate: Option<bool>,
        #[serde(default)]
        splash: Option<bool>,
        #[serde(default)]
        bounciness: Option<f32>,
        #[serde(default)]
        friction: Option<f32>,
        #[serde(default)]
        size_end: Option<f32>,
        #[serde(default)]
        stretch: Option<f32>,
        /// Color RGB base de los líquidos (`water`) o de la luz (`light`); el
        /// motor conserva el gradiente alfa del preset.
        #[serde(default)]
        color: Option<[f32; 3]>,
        /// Light/fire: point light intensity.
        #[serde(default)]
        intensity: Option<f32>,
        /// Light/fire: reach of the light in metres (smooth to zero at range).
        #[serde(default)]
        range: Option<f32>,
        /// Light/fire: render an omnidirectional shadow map.
        #[serde(default)]
        cast_shadows: Option<bool>,
        /// Fire only: emit the point light from the flame body.
        #[serde(default)]
        light_enabled: Option<bool>,
        /// Fire only: light flicker amount (0..1).
        #[serde(default)]
        flicker: Option<f32>,
        /// Soft particles and their fade band.
        #[serde(default)]
        soft: Option<bool>,
        #[serde(default)]
        softness: Option<f32>,
        /// F5: id asignado por la UI (ids altos) para poder borrar el emisor después.
        #[serde(default)]
        id: Option<u64>,
    },
    /// Updates only the given keys of an existing emitter (by id).
    SetParticleEmitter {
        id: u64,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        radius: Option<f32>,
        #[serde(default)]
        rate: Option<f32>,
        #[serde(default)]
        max_particles: Option<u32>,
        #[serde(default)]
        velocity: Option<[f32; 3]>,
        #[serde(default)]
        spread: Option<f32>,
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        size_variation: Option<f32>,
        #[serde(default)]
        life: Option<f32>,
        #[serde(default)]
        life_variation: Option<f32>,
        #[serde(default)]
        gravity: Option<f32>,
        #[serde(default)]
        drag: Option<f32>,
        #[serde(default)]
        turbulence: Option<f32>,
        #[serde(default)]
        ground_y: Option<f32>,
        #[serde(default)]
        spin: Option<f32>,
        #[serde(default)]
        billboard: Option<u32>,
        #[serde(default)]
        cohesion: Option<f32>,
        #[serde(default)]
        wind: Option<[f32; 2]>,
        #[serde(default)]
        ground_collision: Option<bool>,
        #[serde(default)]
        accumulate: Option<bool>,
        #[serde(default)]
        splash: Option<bool>,
        #[serde(default)]
        bounciness: Option<f32>,
        #[serde(default)]
        friction: Option<f32>,
        #[serde(default)]
        size_end: Option<f32>,
        #[serde(default)]
        stretch: Option<f32>,
        #[serde(default)]
        color: Option<[f32; 3]>,
        #[serde(default)]
        intensity: Option<f32>,
        #[serde(default)]
        range: Option<f32>,
        #[serde(default)]
        cast_shadows: Option<bool>,
        /// Fire only: emit the point light from the flame body.
        #[serde(default)]
        light_enabled: Option<bool>,
        /// Fire only: light flicker amount (0..1).
        #[serde(default)]
        flicker: Option<f32>,
        #[serde(default)]
        soft: Option<bool>,
        #[serde(default)]
        softness: Option<f32>,
    },
    RemoveParticleEmitter {
        id: u64,
    },
    ClearParticleEmitters,
    /// Lista los emisores de particulas de la escena activa (respuesta:
    /// `particle_emitter_list`).
    ListParticleEmitters,
    /// Cubo de líquidos: añade una fuente que se expande por
    /// la rejilla de agua. `cell_size` en metros (0.5 por defecto en la UI).
    AddWaterSource {
        #[serde(default)]
        position: [f32; 3],
        #[serde(default = "default_water_cell_size")]
        cell_size: f32,
        /// Water cubes (volume); each one adds reach on open ground.
        #[serde(default = "default_water_amount")]
        amount: f32,
        /// Fill the closed basin around `position` up to this world height.
        #[serde(default)]
        fill_level: Option<f32>,
        #[serde(default = "default_water_color")]
        color: [f32; 3],
        #[serde(default = "default_water_viscosity")]
        viscosity: f32,
        #[serde(default = "default_water_cohesion")]
        cohesion: f32,
        #[serde(default)]
        id: Option<u64>,
    },
    RemoveWaterSource {
        id: u64,
    },
    ClearWater,
    /// Mass water (lake, sea): a level over an area, never simulated. Upsert
    /// by id. `size` zero reaches the limits of the world.
    AddMassWater {
        #[serde(default)]
        position: [f32; 3],
        #[serde(default)]
        size: [f32; 2],
        /// World height of the surface; defaults to 1 m above `position`.
        #[serde(default)]
        level: Option<f32>,
        #[serde(default = "default_water_color")]
        color: [f32; 3],
        #[serde(default)]
        id: Option<u64>,
    },
    RemoveMassWater {
        id: u64,
    },
    /// Emits `water_state`; `position` also reports the water at that point.
    QueryWater {
        #[serde(default)]
        position: Option<[f32; 3]>,
    },
    /// Clima global (F2/F6-bis): lluvia, nieve o niebla con seguimiento de cámara.
    /// "none" lo retira. `fall_speed` (multiplicador 0.25–3) y `wind_x` (m/s,
    /// negativo = hacia la izquierda) solo afectan a lluvia/nieve.
    SetParticleEnvironment {
        kind: String,
        #[serde(default)]
        intensity: Option<f32>,
        #[serde(default)]
        fall_speed: Option<f32>,
        #[serde(default)]
        wind_x: Option<f32>,
    },
}

fn default_particle_material() -> String {
    "fire".to_string()
}

fn default_water_amount() -> f32 {
    1.0
}

fn default_water_cell_size() -> f32 {
    crate::engine3d::water::DEFAULT_CELL_SIZE
}

fn default_water_color() -> [f32; 3] {
    crate::engine3d::water::DEFAULT_LIQUID_COLOR
}

fn default_water_viscosity() -> f32 {
    crate::engine3d::water::DEFAULT_VISCOSITY
}

fn default_water_cohesion() -> f32 {
    crate::engine3d::water::DEFAULT_COHESION
}
