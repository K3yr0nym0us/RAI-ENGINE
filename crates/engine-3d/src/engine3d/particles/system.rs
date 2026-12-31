use super::config::{
    demo_emitter_id, is_demo_emitter_id, is_demo_showcase_pose, particle_demo_slots,
};
use crate::engine3d::config_3d::lod_transition::hysteresis_level;

use super::{EmitterConfig, EmitterParams, MIN_PARTICLES, MaterialKind};
use rai_engine_core::scripting::ParticleEmitterPatch;
/// Fracción de la emisión en LOD 0, 1 y 2.
const LOD_RATE: [f32; 3] = [1.0, 0.5, 0.25];

/// Un emisor vivo: configuración + estado de simulación (todo CPU).
pub struct Emitter {
    pub id: u64,
    pub config: EmitterConfig,
    /// Contador de ping-pong PROPIO (precisión 1 del plan): solo avanza cuando este emisor
    /// ejecuta su compute ese frame. Un emisor desactivado o en pausa no se desincroniza.
    pub sim_step: u32,
    /// Semilla RNG que avanza por frame de sim.
    pub seed: u32,
    /// Acarreo fraccional de la emisión: `rate * dt` puede ser < 1 por frame.
    pub spawn_carry: f32,
    /// F6: `true` cuando el emisor reutiliza un id cuyo pool puede tener partículas
    /// viejas (el clima se reemplaza con el MISMO id): el primer frame pide al pool
    /// reiniciar contadores e indirecto, en vez de esperar a que mueran las antiguas.
    pub reset: bool,
    /// Halos del sol: el único emisor de un solo disparo (nace una vez).
    burst_done: bool,
    /// Nivel de LOD por distancia.
    lod: u8,
}

impl Emitter {
    fn new(id: u64, config: EmitterConfig) -> Self {
        Self {
            id,
            config,
            sim_step: 0,
            seed: 0x9E37_79B9 ^ id as u32,
            spawn_carry: 0.0,
            reset: false,
            burst_done: false,
            lod: 0,
        }
    }
}

/// Lote que el engine le pasa al `FrameRenderer` cada frame por emisor activo.
///
/// `read_is_a`/`spawn`/`seed` ya quedan resueltos aquí: al construir el lote, el emisor
/// AVANZA su `sim_step` (por eso solo se construye cuando el emisor va a simular).
pub struct ParticleBatch {
    pub id: u64,
    pub max_particles: u32,
    /// Partículas nuevas este frame (acarreo incluido, ya acotado por capacidad).
    pub spawn: u32,
    /// 1 = el pool debe reiniciar contadores/indirecto antes de simular (clima
    /// reemplazado con el mismo id, F6).
    pub reset: u32,
    /// Emisión estimada del frame siguiente para `build_indirect.comp`.
    pub next_spawn: u32,
    pub dt: f32,
    pub seed: u32,
    pub read_is_a: u32,
    /// 0 = blending aditivo (fuego), 1 = alpha estándar (lluvia/nieve).
    pub blend_alpha: u32,
    /// 1 = renderizar por WBOIT (humo/niebla, F3) en vez del pase directo.
    pub wboit: u32,
    /// Soft particles (F3): desvanecer contra la depth del forward.
    pub soft: u32,
    /// Banda (m) de ese desvanecimiento: viaja al push `depth_params.z`.
    pub softness: f32,
    pub params: EmitterParams,
}

/// Reconstruye una configuración completa desde el snapshot, partiendo del preset del
/// material (colores/volumen de cámara) y aplicando los campos guardados encima.
fn config_from_saved(
    material: MaterialKind,
    saved: &crate::engine3d::ipc::SaveParticleEmitterSnapshot,
) -> EmitterConfig {
    let mut config = match material {
        MaterialKind::Fire => EmitterConfig::fire_demo(),
        MaterialKind::Smoke => EmitterConfig::smoke(),
        MaterialKind::Fog => EmitterConfig::scene_fog(),
        MaterialKind::Rain => EmitterConfig::rain(1.0, 1.0, 0.0),
        MaterialKind::Snow => EmitterConfig::snow(1.0, 1.0, 0.0),
        MaterialKind::Sand => EmitterConfig::sand(),
        MaterialKind::Water => EmitterConfig::water(),
        MaterialKind::Sun => EmitterConfig::sun([0.0; 3], 0.5),
        MaterialKind::Light => EmitterConfig::light(saved.position),
    };
    config.follow_camera = false; // lo guardado usa posición fija
    config.enabled = saved.enabled;
    config.origin = saved.position;
    config.radius = saved.radius;
    config.rate = saved.rate;
    config.max_particles = saved.max_particles.max(MIN_PARTICLES);
    config.velocity = saved.velocity;
    config.spread = saved.spread;
    config.size = saved.size;
    config.size_variation = saved.size_variation;
    config.life = saved.life;
    config.life_variation = saved.life_variation;
    config.gravity = saved.gravity;
    config.drag = saved.drag;
    config.turbulence = saved.turbulence;
    config.cohesion = saved.cohesion;
    config.ground_y = saved.ground_y;
    config.spin = saved.spin;
    config.wind = saved.wind;
    config.billboard_mode = saved.billboard;
    config.soft = saved.soft;
    config.softness = saved.softness;
    config.ground_collision = saved.ground_collision;
    config.accumulate = saved.accumulate;
    config.splash = saved.splash;
    config.bounciness = saved.bounciness;
    config.friction = saved.friction;
    config.size_end = saved.size_end;
    config.stretch = saved.stretch;
    config.intensity = saved.intensity.max(0.0);
    let legacy_fire = material == MaterialKind::Fire && saved.light_enabled.is_none();
    match material {
        MaterialKind::Fire => {
            let preset = EmitterConfig::fire_demo();
            // Existing fires had light_range 0 and no light switch: light them
            // by default unless the save explicitly disables the light.
            config.light_enabled = saved.light_enabled.unwrap_or(true);
            config.light_range = if saved.range > 0.0 {
                saved.range
            } else {
                preset.light_range
            };
            if legacy_fire {
                // Old UI snapshots carried the unused particle intensity (1.0)
                // and the pinned `cast_shadows = false`; restore the fire light
                // preset so existing fires both light up and cast shadows.
                if saved.intensity <= 1.0 {
                    config.intensity = preset.intensity;
                }
                config.cast_shadows = true;
            } else {
                config.cast_shadows = saved.cast_shadows;
            }
            if let Some(flicker) = saved.flicker.filter(|v| v.is_finite()) {
                config.flicker = flicker.clamp(0.0, 1.0);
            }
        }
        MaterialKind::Light => {
            config.light_enabled = true;
            config.light_range = if saved.range > 0.0 {
                saved.range
            } else {
                EmitterConfig::light(saved.position).light_range
            };
            if let Some(color) = saved.color {
                let channel = |value: f32| value.clamp(0.0, 1.0);
                config.color_start = [channel(color[0]), channel(color[1]), channel(color[2]), 1.0];
                config.color_end = config.color_start;
            }
            config.cast_shadows = saved.cast_shadows;
        }
        _ => {
            config.light_enabled = false;
            config.cast_shadows = saved.cast_shadows;
        }
    }
    config
}

/// Default ceiling on the summed effective pool capacities of every live emitter.
/// The simulation/draw shaders never keep more particles than an emitter's capacity
/// (`params.misc.y`), so bounding that sum in `batches()` bounds the total number of
/// live particles across all emitters. 32768 slots is ~4 MiB of ping-pong particle
/// buffers and leaves headroom over the heaviest presets (rain at intensity 10 asks
/// for 5120 on its own).
pub const DEFAULT_MAX_PARTICLES_GLOBAL: u32 = 32_768;

/// Delta time máximo entregado al kernel: un hitch de 2 s no debe teleportar partículas.
pub(super) const MAX_DT: f32 = 0.05;

/// Id reservado del emisor de clima (único por sistema: lluvia o nieve, F2).
pub(super) const WEATHER_ID: u64 = u64::MAX;
/// Corona del sol: emisor interno que sigue al icono, no se guarda ni se edita.
/// Queda fuera del rango de la UI (`0x6000…`) y del de la demo (`0x00D0…`).
pub const SUN_EMITTER_ID: u64 = 0x7000_0000_0000_0000;

/// From here up ids are chosen by the caller (UI emitters, water, sun): the
/// automatic allocator stays below, so it never takes one the UI hands out.
const EXTERNAL_ID_BASE: u64 = 0x6000_0000_0000_0000;

pub struct ParticleSystem {
    pub(super) emitters: Vec<Emitter>,
    next_id: u64,
    /// Ceiling on the summed effective `max_particles` handed out by `batches()`.
    max_particles_global: u32,
    /// Distancias de LOD 1 y 2; vacío con el LOD apagado.
    lod_thresholds: Vec<f32>,
}

impl Default for ParticleSystem {
    fn default() -> Self {
        Self {
            emitters: Vec::new(),
            next_id: 0,
            max_particles_global: DEFAULT_MAX_PARTICLES_GLOBAL,
            lod_thresholds: Vec::new(),
        }
    }
}

impl ParticleSystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current global particle budget (see [`DEFAULT_MAX_PARTICLES_GLOBAL`]).
    pub fn max_particles_global(&self) -> u32 {
        self.max_particles_global
    }

    /// Sets the global particle budget. Clamped to at least 1 so a zero value cannot
    /// silently disable every emitter.
    pub fn set_max_particles_global(&mut self, value: u32) {
        self.max_particles_global = value.max(1);
    }

    /// Ajustes de LOD del frame: de lejos cada emisor emite menos. Las
    /// partículas vivas terminan solas, así que el cambio no salta.
    pub fn set_distance_lod(&mut self, thresholds: &[f32]) {
        self.lod_thresholds.clear();
        self.lod_thresholds.extend_from_slice(thresholds);
    }

    /// Crea un emisor y devuelve su id.
    pub fn add(&mut self, config: EmitterConfig) -> u64 {
        while self.contains(self.next_id) {
            self.next_id += 1;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.emitters.push(Emitter::new(id, config));
        id
    }

    /// Moves the automatic ids past `id`, which is now taken.
    fn skip_id(&mut self, id: u64) {
        if id < EXTERNAL_ID_BASE {
            self.next_id = self.next_id.max(id + 1);
        }
    }

    /// Fuego, humo, arena, agua y niebla en x=14.5, de z=-14.5 a z=6.
    pub fn seed_default_showcase(&mut self) {
        for (index, slot) in particle_demo_slots().into_iter().enumerate() {
            self.add_or_with_id(Some(demo_emitter_id(index)), slot.config);
        }
    }

    fn is_demo_showcase_emitter(emitter: &Emitter) -> bool {
        is_demo_emitter_id(emitter.id)
            || is_demo_showcase_pose(emitter.config.material, emitter.config.origin)
    }

    /// Quita la fila demo; conserva clima y emisores creados por el usuario.
    pub fn remove_demo_showcase(&mut self) -> usize {
        let before = self.emitters.len();
        self.emitters
            .retain(|emitter| !Self::is_demo_showcase_emitter(emitter));
        before - self.emitters.len()
    }

    pub fn demo_showcase_count(&self) -> usize {
        self.emitters
            .iter()
            .filter(|emitter| Self::is_demo_showcase_emitter(emitter))
            .count()
    }

    /// Alta o reemplazo con id externo (la UI usa ids altos para no chocar con los del
    /// motor). Si el id ya existe, actualiza la config in-place en vez de crear otro
    /// emisor; si no viene id, asigna el siguiente automático.
    pub fn add_or_with_id(&mut self, id: Option<u64>, config: EmitterConfig) -> u64 {
        match id {
            Some(id) if id != WEATHER_ID => {
                if let Some(existing) = self.emitters.iter_mut().find(|emitter| emitter.id == id) {
                    existing.config = config;
                    existing.spawn_carry = 0.0;
                    existing.reset = true;
                    existing.burst_done = false;
                    return id;
                }
                self.skip_id(id);
                self.emitters.push(Emitter::new(id, config));
                id
            }
            _ => self.add(config),
        }
    }

    /// Mantiene la corona del sol pegada al icono y al tamaño de su esfera. Si el
    /// emisor no existe (escena recién cargada o `clear`), lo recrea.
    pub fn sync_sun_emitter(&mut self, origin: [f32; 3], radius: f32, color: [f32; 4]) {
        if let Some(emitter) = self
            .emitters
            .iter_mut()
            .find(|emitter| emitter.id == SUN_EMITTER_ID)
        {
            emitter.config.origin = origin;
            emitter.config.radius = radius;
            emitter.config.size = radius * 6.0;
            emitter.config.color_start = color;
            emitter.config.color_end = color;
        } else {
            let mut config = EmitterConfig::sun(origin, radius);
            config.color_start = color;
            config.color_end = color;
            let mut emitter = Emitter::new(SUN_EMITTER_ID, config);
            // Si el sol se recreó tras limpiar la escena, el pool puede conservar
            // chispas de la posición anterior: las descarta en el primer lote.
            emitter.reset = true;
            self.emitters.push(emitter);
        }
    }

    /// Configuration of every user emitter, to restore them when play stops.
    pub fn emitter_configs(&self) -> Vec<(u64, EmitterConfig)> {
        self.emitters
            .iter()
            .filter(|e| e.id != WEATHER_ID && e.id != SUN_EMITTER_ID)
            .map(|e| (e.id, e.config.clone()))
            .collect()
    }

    /// Drops emitters created since `configs` was taken and brings back the
    /// removed or replaced ones.
    pub fn restore_emitter_configs(&mut self, configs: &[(u64, EmitterConfig)]) {
        self.emitters.retain(|e| {
            e.id == WEATHER_ID
                || e.id == SUN_EMITTER_ID
                || configs.iter().any(|(id, _)| *id == e.id)
        });
        for (id, config) in configs {
            let unchanged = self
                .emitters
                .iter()
                .any(|e| e.id == *id && format!("{:?}", e.config) == format!("{config:?}"));
            if !unchanged {
                self.add_or_with_id(Some(*id), config.clone());
            }
        }
    }

    /// Applies only the given keys to an existing emitter. Toggling `enabled`
    /// resets its pool/orb so it comes back clean when re-enabled.
    pub fn patch_emitter(&mut self, id: u64, patch: &ParticleEmitterPatch) -> bool {
        let Some(emitter) = self.emitters.iter_mut().find(|emitter| emitter.id == id) else {
            return false;
        };
        let was_enabled = emitter.config.enabled;
        emitter.config.apply_patch(patch);
        if patch.enabled.is_some() && was_enabled != emitter.config.enabled {
            emitter.reset = true;
            emitter.burst_done = false;
            emitter.spawn_carry = 0.0;
        }
        true
    }

    /// Parameter maps published to Rhai for `engine.get_particle_emitter(id)`.
    pub fn script_params(&self) -> Vec<(u64, serde_json::Value)> {
        self.emitters
            .iter()
            .map(|emitter| (emitter.id, emitter.config.script_map()))
            .collect()
    }

    /// Default parameter maps per material for `engine.get_particle_emitter`
    /// while an emitter added in the same script has not reached the engine yet.
    pub fn script_presets() -> Vec<(String, serde_json::Value)> {
        use MaterialKind::*;
        [Fire, Smoke, Fog, Rain, Snow, Sand, Water, Sun, Light]
            .into_iter()
            .map(|material| {
                let config = match material {
                    Fire => EmitterConfig::fire_demo(),
                    Smoke => EmitterConfig::smoke(),
                    Fog => EmitterConfig::scene_fog(),
                    Rain => EmitterConfig::rain(1.0, 1.0, 0.0),
                    Snow => EmitterConfig::snow(1.0, 1.0, 0.0),
                    Sand => EmitterConfig::sand(),
                    Water => EmitterConfig::water(),
                    Sun => EmitterConfig::sun([0.0; 3], 0.5),
                    Light => EmitterConfig::light([0.0; 3]),
                };
                (material.wire().to_string(), config.script_map())
            })
            .collect()
    }

    pub fn contains(&self, id: u64) -> bool {
        self.emitters.iter().any(|emitter| emitter.id == id)
    }

    /// Ids vivos, para que Rhai pueda consultar `has_particle_emitter`.
    pub fn ids(&self) -> Vec<u64> {
        self.emitters.iter().map(|emitter| emitter.id).collect()
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.emitters.len();
        self.emitters.retain(|emitter| emitter.id != id);
        before != self.emitters.len()
    }

    pub fn clear(&mut self) {
        self.emitters.clear();
    }

    /// Velocidad de caída base (m/s, negativa) del preset de cada clima; el multiplicador
    /// de la UI escala sobre esto.
    pub fn base_fall(kind: MaterialKind) -> f32 {
        match kind {
            MaterialKind::Rain => -18.0,
            MaterialKind::Snow => -1.6,
            _ => 0.0,
        }
    }

    /// Clima global (F2/F6-bis): un único emisor reservado para lluvia/nieve/niebla.
    /// `kind = None` (IPC "none") lo retira. `fall_multiplier` y `wind_x` solo afectan a
    /// lluvia/nieve (la niebla deriva, no cae). Cambiar de clima destruye el emisor
    /// anterior y crea uno nuevo: el pool GPU recicla por inactividad, sin fuga.
    pub fn set_weather(
        &mut self,
        kind: Option<MaterialKind>,
        intensity: f32,
        fall_multiplier: f32,
        wind_x: f32,
    ) {
        self.emitters.retain(|emitter| emitter.id != WEATHER_ID);
        let Some(kind) = kind else {
            return;
        };
        let fall = fall_multiplier.clamp(0.25, 3.0);
        let config = match kind {
            MaterialKind::Rain => EmitterConfig::rain(intensity, fall, wind_x),
            MaterialKind::Snow => EmitterConfig::snow(intensity, fall, wind_x),
            MaterialKind::Fog => EmitterConfig::fog(intensity),
            // Humo y fuego son emisores de escena (add_particle_emitter), no clima;
            // arena/agua llegan en F4.
            MaterialKind::Fire
            | MaterialKind::Smoke
            | MaterialKind::Sand
            | MaterialKind::Water
            | MaterialKind::Sun
            | MaterialKind::Light => {
                return;
            }
        };
        let mut emitter = Emitter::new(WEATHER_ID, config);
        // El pool puede seguir teniendo las partículas del clima anterior (mismo id):
        // pedir reset para que el nuevo clima arranque vacío al instante.
        emitter.reset = true;
        self.emitters.push(emitter);
    }

    /// Restaura el estado desde el snapshot de persistencia (F5): reemplaza todo el
    /// sistema por lo guardado. Los colores vienen del preset del material.
    pub fn restore(&mut self, snapshot: &crate::engine3d::ipc::SaveParticlesSnapshot) {
        self.clear();
        if let Some(weather) = &snapshot.weather {
            let kind = MaterialKind::from_wire(&weather.kind).filter(|kind| {
                matches!(
                    kind,
                    MaterialKind::Rain | MaterialKind::Snow | MaterialKind::Fog
                )
            });
            if let Some(kind) = kind {
                self.set_weather(
                    Some(kind),
                    weather.intensity,
                    weather.fall_speed,
                    weather.wind_x,
                );
            }
        }
        for saved in &snapshot.emitters {
            let Some(material) = MaterialKind::from_wire(&saved.material) else {
                continue;
            };
            let mut emitter = Emitter::new(saved.id, config_from_saved(material, saved));
            // El pool GPU puede conservar emisores de la escena anterior con estos ids.
            emitter.reset = true;
            self.emitters.push(emitter);
            self.skip_id(saved.id);
        }
    }

    /// ¿Hay emisor de clima activo? (lo consulta la UI del editor, F5.)
    #[allow(dead_code)]
    pub fn weather_active(&self) -> Option<MaterialKind> {
        self.emitters
            .iter()
            .find(|emitter| emitter.id == WEATHER_ID)
            .map(|emitter| emitter.config.material)
    }

    /// Snapshot de persistencia (F5): clima + emisores de escena con configuración.
    pub fn export(&self) -> crate::engine3d::ipc::SaveParticlesSnapshot {
        use crate::engine3d::ipc::{
            SaveParticleEmitterSnapshot, SaveParticlesSnapshot, SaveWeatherSnapshot,
        };

        let mut weather = None;
        let mut emitters = Vec::new();
        for emitter in &self.emitters {
            // La corona del sol se regenera desde la posición del icono al cargar.
            if emitter.id == SUN_EMITTER_ID {
                continue;
            }
            let config = &emitter.config;
            if emitter.id == WEATHER_ID {
                // El multiplicador de caída se recalcula contra la base del material
                // (la configuración guarda la velocidad final, no el multiplicador).
                let fall_multiplier = if Self::base_fall(config.material) != 0.0 {
                    config.velocity[1] / Self::base_fall(config.material)
                } else {
                    1.0
                };
                weather = Some(SaveWeatherSnapshot {
                    kind: config.material.wire().to_string(),
                    intensity: config.intensity,
                    fall_speed: fall_multiplier,
                    wind_x: config.wind[0],
                });
                continue;
            }
            emitters.push(SaveParticleEmitterSnapshot {
                id: emitter.id,
                material: config.material.wire().to_string(),
                enabled: config.enabled,
                position: config.origin,
                radius: config.radius,
                rate: config.rate,
                max_particles: config.max_particles,
                velocity: config.velocity,
                spread: config.spread,
                size: config.size,
                size_variation: config.size_variation,
                life: config.life,
                life_variation: config.life_variation,
                gravity: config.gravity,
                drag: config.drag,
                turbulence: config.turbulence,
                cohesion: config.cohesion,
                ground_y: config.ground_y,
                spin: config.spin,
                wind: config.wind,
                billboard: config.billboard_mode,
                soft: config.soft,
                softness: config.softness,
                ground_collision: config.ground_collision,
                accumulate: config.accumulate,
                splash: config.splash,
                bounciness: config.bounciness,
                friction: config.friction,
                size_end: config.size_end,
                stretch: config.stretch,
                intensity: config.intensity,
                range: config.light_range,
                cast_shadows: config.cast_shadows,
                light_enabled: (config.material == MaterialKind::Fire)
                    .then_some(config.light_enabled),
                flicker: (config.material == MaterialKind::Fire).then_some(config.flicker),
                amount: None,
                fill_level: None,
                cell_size: None,
                color: (config.material == MaterialKind::Light).then(|| {
                    [
                        config.color_start[0],
                        config.color_start[1],
                        config.color_start[2],
                    ]
                }),
                viscosity: None,
                area: None,
            });
        }
        SaveParticlesSnapshot { weather, emitters }
    }

    // Los consume la UI del editor (F5, dropdown del sidebar derecho).
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.emitters.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.emitters.is_empty()
    }

    /// Point lights declared by `MaterialKind::Light` and `MaterialKind::Fire`
    /// emitters for this frame. `time` is seconds of engine time (flicker is a
    /// pure function of it, so it is frame-rate independent).
    pub fn point_light_sources(&self, time: f32) -> Vec<super::light::PointLightSource> {
        use super::light::{
            POINT_LIGHT_NEAR, PointLightSource, fire_flicker, fire_light_body,
            fire_light_intensity, fire_light_range, fire_light_scale, fire_light_suppression,
        };
        self.emitters
            .iter()
            .filter(|emitter| {
                let config = &emitter.config;
                config.enabled
                    && (config.material == MaterialKind::Light
                        || (config.material == MaterialKind::Fire && config.light_enabled))
            })
            .map(|emitter| {
                let config = &emitter.config;
                if config.material == MaterialKind::Fire {
                    // Effective rate respects the emitter's current LOD, so far
                    // fires emit proportionally less light.
                    let lod_rate = LOD_RATE[usize::from(emitter.lod.min(2))];
                    let scale = fire_light_scale(config.size, config.rate.max(0.0) * lod_rate);
                    let body = fire_light_body(
                        config.origin,
                        config.velocity[1],
                        config.life,
                        config.size,
                    );
                    let flicker =
                        fire_flicker(emitter.id, time, config.flicker, 0.04 * scale.max(0.5));
                    let range = fire_light_range(config.light_range, scale);
                    let suppress = fire_light_suppression(config.radius, config.size)
                        .min((range * 0.5).max(POINT_LIGHT_NEAR));
                    PointLightSource {
                        id: emitter.id,
                        position: [
                            body[0] + flicker.position[0],
                            body[1] + flicker.position[1],
                            body[2] + flicker.position[2],
                        ],
                        color: [
                            config.color_start[0] * flicker.color[0],
                            config.color_start[1] * flicker.color[1],
                            config.color_start[2] * flicker.color[2],
                        ],
                        intensity: fire_light_intensity(config.intensity, scale)
                            * flicker.intensity,
                        range,
                        cast_shadows: config.cast_shadows,
                        shadow_position: body,
                        shadow_near: suppress.max(POINT_LIGHT_NEAR),
                        occluder_radius: suppress,
                    }
                } else {
                    PointLightSource {
                        id: emitter.id,
                        position: config.origin,
                        color: [
                            config.color_start[0],
                            config.color_start[1],
                            config.color_start[2],
                        ],
                        intensity: config.intensity,
                        range: config.light_range,
                        cast_shadows: config.cast_shadows,
                        shadow_position: config.origin,
                        shadow_near: POINT_LIGHT_NEAR,
                        occluder_radius: 0.0,
                    }
                }
            })
            .collect()
    }

    /// (id, origen) de los emisores de escena (sin el clima): los consume el
    /// picking del viewport para abrir las propiedades con un click (F5).
    pub fn pickable(&self) -> impl Iterator<Item = (u64, [f32; 3])> + '_ {
        self.emitters
            .iter()
            .filter(|emitter| {
                emitter.config.enabled && emitter.id != WEATHER_ID && emitter.id != SUN_EMITTER_ID
            })
            .map(|emitter| (emitter.id, emitter.config.origin))
    }

    /// Lotes del frame: cada emisor activo avanza su `sim_step` y su RNG aquí, así que
    /// solo se llama cuando el frame realmente va a simular (precisión 1 del plan).
    /// `camera_pos` re-centra los emisores con `follow_camera` (clima, F2).
    pub fn batches(&mut self, delta_time: f32, camera_pos: [f32; 3]) -> Vec<ParticleBatch> {
        let dt = delta_time.clamp(0.0, MAX_DT);
        // Global budget, spent in emitter (insertion) order: earlier emitters keep
        // their full per-emitter capacity, later ones are trimmed to what remains.
        // Applied here — the one path every emitter goes through — instead of in
        // `add()`, so `add_or_with_id`/`set_weather`/`restore` cannot bypass it, and
        // stored configs (and therefore saves) are never mutated.
        let mut remaining_global = self.max_particles_global;
        let thresholds = &self.lod_thresholds;
        self.emitters
            .iter_mut()
            .filter(|emitter| emitter.config.enabled)
            .map(|emitter| {
                let config = &emitter.config;
                // El clima sigue a la cámara: su distancia es cero.
                let distance = if config.follow_camera {
                    0.0
                } else {
                    let offset =
                        glam::Vec3::from_array(config.origin) - glam::Vec3::from_array(camera_pos);
                    (offset.length() - config.radius.max(0.0)).max(0.0)
                };
                emitter.lod =
                    hysteresis_level(usize::from(emitter.lod), distance, thresholds) as u8;
                let rate = config.rate.max(0.0) * LOD_RATE[usize::from(emitter.lod.min(2))];
                let requested_particles = config.max_particles.max(MIN_PARTICLES);
                // Per-emitter floor first, then the global trim: once the budget is
                // spent a later emitter can end up below MIN_PARTICLES (or at 0,
                // which the shaders treat as "keep nothing"). Computed before the
                // spawn branch so the sun halo below can look at its real capacity.
                let max_particles = requested_particles.min(remaining_global);
                remaining_global = remaining_global.saturating_sub(max_particles);
                let (spawn, next_spawn, origin) =
                    if matches!(config.material, MaterialKind::Sun | MaterialKind::Light) {
                        // Un único halo persistente: se emite una vez y nunca se
                        // recicla. El kernel lo ancla al sol y no lo envejece.
                        let spawn = if emitter.burst_done { 0 } else { 1 };
                        // Only latch once the halo really spawned: with the budget
                        // exhausted spawn is clamped to 0 below, and latching anyway
                        // would lose the halo forever.
                        if spawn == 1 && max_particles > 0 {
                            emitter.burst_done = true;
                        }
                        (spawn, 0, config.origin)
                    } else {
                        // Emisión con acarreo fraccional: rate*dt + resto del frame anterior.
                        emitter.spawn_carry += rate * dt;
                        let spawn = emitter.spawn_carry as u32;
                        emitter.spawn_carry -= spawn as f32;
                        let next_carry = emitter.spawn_carry + rate * dt;
                        let next_spawn = next_carry as u32;
                        let origin = if config.follow_camera {
                            camera_pos
                        } else {
                            config.origin
                        };
                        (spawn, next_spawn, origin)
                    };

                let read_is_a = emitter.sim_step & 1;
                emitter.sim_step = emitter.sim_step.wrapping_add(1);
                let seed = emitter.seed;
                emitter.seed = emitter
                    .seed
                    .wrapping_mul(1_664_525)
                    .wrapping_add(0x9E37_79B9);
                // El reset se consume en el primer lote: el pool limpia las partículas
                // viejas y el clima nuevo arranca vacío (sin esperar su muerte natural).
                let reset = emitter.reset as u32;
                emitter.reset = false;

                let spawn = spawn.min(max_particles.saturating_sub(1));
                let next_spawn = next_spawn.min(max_particles.saturating_sub(1));
                // Niebla (F6): la intensidad es ESPESOR, no cantidad — el alpha escala
                // con ella y la tasa queda fija en el preset.
                let fog_density = if config.material == MaterialKind::Fog {
                    config.intensity
                } else {
                    1.0
                };
                let alpha_start = (config.color_start[3] * fog_density).min(0.95);
                let alpha_end = (config.color_end[3] * fog_density).min(0.95);

                ParticleBatch {
                    id: emitter.id,
                    max_particles,
                    spawn,
                    reset,
                    next_spawn,
                    dt,
                    seed,
                    read_is_a,
                    blend_alpha: config.material.alpha_blend(),
                    wboit: config.material.uses_wboit() as u32,
                    soft: config.soft as u32,
                    softness: config.softness,
                    params: EmitterParams {
                        origin_radius: [origin[0], origin[1], origin[2], config.radius.max(0.0)],
                        velocity_spread: [
                            config.velocity[0],
                            config.velocity[1],
                            config.velocity[2],
                            config.spread.max(0.0),
                        ],
                        size_life: [
                            config.size.max(0.001),
                            config.size_variation.max(0.0),
                            config.life.max(0.05),
                            config.life_variation.max(0.0),
                        ],
                        color_start: [
                            config.color_start[0],
                            config.color_start[1],
                            config.color_start[2],
                            alpha_start,
                        ],
                        color_end: [
                            config.color_end[0],
                            config.color_end[1],
                            config.color_end[2],
                            alpha_end,
                        ],
                        phys: [
                            config.gravity,
                            config.drag.max(0.0),
                            config.turbulence,
                            config.cohesion.clamp(0.0, 1.0),
                        ],
                        env: [config.ground_y, config.spin, config.wind[0], config.wind[1]],
                        misc: [
                            config.material.as_u32(),
                            max_particles,
                            config.billboard_mode,
                            (config.ground_collision as u32)
                                | ((config.accumulate as u32) << 1)
                                | ((config.splash as u32) << 2),
                        ],
                        volume: [
                            config.volume[0].max(0.0),
                            config.volume[1].max(0.0),
                            config.volume[2].max(0.0),
                            0.0,
                        ],
                        collide: [
                            config.bounciness.max(0.0),
                            config.friction.clamp(0.0, 1.0),
                            config.size_end.max(0.0),
                            config.stretch.max(0.0),
                        ],
                    },
                }
            })
            .collect()
    }
}
