use super::{
    BILLBOARD_CAMERA, BILLBOARD_STRETCHED, BILLBOARD_VELOCITY, DEFAULT_SOFTNESS_M, FOG_SOFTNESS_M,
    MIN_PARTICLES, MaterialKind,
};
use rai_engine_core::scripting::ParticleEmitterPatch;

/// Configuración completa de un emisor. La UI del editor (F5) genera esto por comando.
#[derive(Debug, Clone)]
pub struct EmitterConfig {
    pub material: MaterialKind,
    /// `false`: no orb, particles, light or shadows; settings are kept.
    pub enabled: bool,
    pub origin: [f32; 3],
    /// Radio de emisión alrededor del origen (m) — emisores puntuales (fuego).
    pub radius: f32,
    /// Velocidad inicial media (m/s).
    pub velocity: [f32; 3],
    /// Dispersión de la velocidad (m/s).
    pub spread: f32,
    /// Tamaño base del billboard (m).
    pub size: f32,
    pub size_variation: f32,
    /// Vida media (s).
    pub life: f32,
    pub life_variation: f32,
    /// Emisión (partículas por segundo).
    pub rate: f32,
    /// Presupuesto del pool (capacidad máxima de partículas vivas).
    pub max_particles: u32,
    pub color_start: [f32; 4],
    pub color_end: [f32; 4],
    /// Gravedad en +Y (m/s²); el fuego usa valores negativos (flotabilidad).
    pub gravity: f32,
    /// Coeficiente de arrastre exponencial (s⁻¹).
    pub drag: f32,
    /// Amplitud del curl noise (fuego/humo).
    pub turbulence: f32,
    /// F4: cohesión de flujo (0–1); arrastra la velocidad hacia la del emisor
    /// (aproximación de tensión superficial sin búsqueda de vecinos).
    pub cohesion: f32,
    /// Plano de suelo para colisiones (F4) o reciclado (lluvia/nieve).
    pub ground_y: f32,
    /// Giro del billboard (rad/s) alrededor del eje de vista.
    pub spin: f32,
    /// Viento horizontal (m/s) — lluvia/nieve (F2).
    pub wind: [f32; 2],
    /// Semi-extensión del volumen alrededor del origen (m) — materiales que reciclan.
    pub volume: [f32; 3],
    /// `true`: el origen se re-centra en la cámara cada frame (clima).
    pub follow_camera: bool,
    /// 0 = billboard a cámara, 1 = orientado a velocidad (lluvia).
    pub billboard_mode: u32,
    /// Intensidad guardada por la UI (1.0 por defecto; los presets de clima la fijan).
    pub intensity: f32,
    /// Soft particles (F3): desvanecer contra la depth del forward en el borde.
    pub soft: bool,
    /// Distancia (m) de esa banda de desvanecimiento en profundidad de vista:
    /// el fragmento está a plena opacidad a `softness` o más por delante de la
    /// superficie y se apaga al tocarla. La niebla usa `FOG_SOFTNESS_M` (2,0 m,
    /// sprites de 10–20 m); el resto, `DEFAULT_SOFTNESS_M` (0,4 m).
    pub softness: f32,
    /// F4: colisión contra el plano `ground_y` (arena/agua).
    pub ground_collision: bool,
    /// F4: acumulación — al tocar el suelo la partícula se deposita (nieve).
    pub accumulate: bool,
    /// F4: salpicadura — aplastar/morir rápido (agua) o grano que se frena (arena).
    pub splash: bool,
    /// Restitución al colisionar con `ground_y` (0 = no rebota).
    pub bounciness: f32,
    /// Fricción horizontal al suelo [0,1] (1 = se detiene en XZ).
    pub friction: f32,
    /// Multiplicador de tamaño al morir (`sizeOverLife`: 1 = constante).
    pub size_end: f32,
    /// Escala extra del eje de velocidad en billboard estirado (modo 2).
    pub stretch: f32,
    /// `MaterialKind::Light` (and fire light): reach of the point light (m);
    /// smooth attenuation reaches zero here.
    pub light_range: f32,
    /// `MaterialKind::Light` (and fire light): whether this light renders an
    /// omnidirectional shadow map.
    pub cast_shadows: bool,
    /// Fire only: emit the point light from the flame body.
    pub light_enabled: bool,
    /// Fire only: deterministic flicker amount (0 = steady, 1 = maximum).
    pub flicker: f32,
}

impl EmitterConfig {
    /// Preset de fuego para la F1: llama corta y turbulenta que sube.
    pub fn fire_demo() -> Self {
        Self {
            material: MaterialKind::Fire,
            enabled: true,
            origin: [0.0, 0.35, 0.0],
            radius: 0.18,
            velocity: [0.0, 2.4, 0.0],
            spread: 0.55,
            size: 0.35,
            size_variation: 0.55,
            life: 0.50,
            life_variation: 0.45,
            rate: 120.0,
            max_particles: 768,
            // Naranja (el kernel interpola blanco-amarillo → este → rojo oscuro).
            color_start: [1.0, 0.48, 0.08, 0.95],
            color_end: [0.28, 0.02, 0.0, 0.0],
            gravity: 7.9, // flotabilidad +Y (se suma a vel.y)
            drag: 0.50,
            turbulence: 5.1,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 5.5,
            wind: [0.0, 0.0],
            volume: [0.0, 0.0, 0.0],
            follow_camera: false,
            billboard_mode: BILLBOARD_CAMERA,
            // Light intensity; the engine scales it with flame size/rate.
            intensity: 4.0,
            soft: true,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: false,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.0,
            size_end: 0.12,
            stretch: 0.0,
            light_range: 8.0,
            cast_shadows: true,
            light_enabled: true,
            flicker: 0.35,
        }
    }

    /// Halo del sol: UNA sola partícula grande que no se recicla ni envejece.
    /// El kernel la ancla al icono cada frame, así que sigue al sol sin crear
    /// ni destruir chispas. Blanco cálido (mezcla de blanco y amarillo, más
    /// cerca del primero) con blend aditivo sobre el HDR.
    pub fn sun(origin: [f32; 3], radius: f32) -> Self {
        Self {
            material: MaterialKind::Sun,
            enabled: true,
            origin,
            radius,
            velocity: [0.0, 0.0, 0.0],
            spread: 0.0,
            size: radius * 6.0,
            size_variation: 0.0,
            // Vida "infinita": el kernel no la envejece ni la descarta.
            life: 1.0e9,
            life_variation: 0.0,
            rate: 0.0,
            max_particles: 8,
            color_start: [1.0, 0.95, 0.72, 1.0],
            color_end: [1.0, 0.95, 0.72, 1.0],
            gravity: 0.0,
            drag: 0.0,
            turbulence: 0.0,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 0.0,
            wind: [0.0, 0.0],
            volume: [0.0, 0.0, 0.0],
            follow_camera: false,
            billboard_mode: BILLBOARD_CAMERA,
            intensity: 1.0,
            soft: false,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: false,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.0,
            size_end: 1.0,
            stretch: 0.0,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Preset de luz puntual: una esfera emisiva estacionaria (núcleo + corona)
    /// que ilumina la escena y proyecta sombras omnidireccionales.
    pub fn light(position: [f32; 3]) -> Self {
        Self {
            material: MaterialKind::Light,
            enabled: true,
            origin: position,
            radius: 0.0,
            velocity: [0.0, 0.0, 0.0],
            spread: 0.0,
            // Radio visible de la orbe (m); el shader lo agranda para la corona.
            size: 0.5,
            size_variation: 0.0,
            life: 1.0e9,
            life_variation: 0.0,
            rate: 0.0,
            max_particles: 8,
            color_start: [1.0, 0.94, 0.82, 1.0],
            color_end: [1.0, 0.94, 0.82, 1.0],
            gravity: 0.0,
            drag: 0.0,
            turbulence: 0.0,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 0.0,
            wind: [0.0, 0.0],
            volume: [0.0, 0.0, 0.0],
            follow_camera: false,
            billboard_mode: BILLBOARD_CAMERA,
            intensity: 4.0,
            soft: false,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: false,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.0,
            size_end: 1.0,
            stretch: 0.0,
            light_range: 15.0,
            cast_shadows: true,
            light_enabled: true,
            flicker: 0.0,
        }
    }

    /// Preset de humo (F3): gris oscuro, sube lento, crece con la edad y se desvanece.
    /// Renderiza por WBOIT con soft particles.
    pub fn smoke() -> Self {
        Self {
            material: MaterialKind::Smoke,
            enabled: true,
            origin: [0.0, 0.3, 0.0],
            radius: 0.3,
            velocity: [0.0, 1.15, 0.0],
            spread: 0.3,
            size: 0.75,
            size_variation: 0.4,
            life: 2.7,
            life_variation: 0.4,
            rate: 60.0,
            max_particles: 1024,
            color_start: [0.16, 0.16, 0.19, 0.55],
            color_end: [0.36, 0.36, 0.4, 0.0],
            gravity: 1.4,
            drag: 0.55,
            turbulence: 1.2,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 0.0,
            wind: [0.0, 0.0],
            volume: [0.0, 0.0, 0.0],
            follow_camera: false,
            billboard_mode: BILLBOARD_CAMERA,
            intensity: 1.0,
            soft: true,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: false,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.0,
            size_end: 1.9,
            stretch: 0.0,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Preset de niebla (F3/F6): nubes enormes sin forma apoyadas en el suelo, WBOIT +
    /// soft particles. La intensidad NO sube la cantidad de nubes: las hace más espesas
    /// (el alpha escala con ella en `batches`); la tasa es fija para que la capa se
    /// forme en pocos segundos. `intensity` escala la opacidad.
    pub fn fog(intensity: f32) -> Self {
        let intensity = intensity.clamp(1.0, 10.0);
        Self {
            material: MaterialKind::Fog,
            enabled: true,
            origin: [0.0, 0.0, 0.0],
            radius: 0.0,
            velocity: [0.35, 0.0, 0.25],
            spread: 0.15,
            size: 9.0,
            size_variation: 0.4,
            life: 45.0,
            life_variation: 0.0,
            rate: 120.0,
            max_particles: 512,
            // Blanco muy transparente: con decenas de billboards solapados
            // (10–24 m) en el centro, 0.05 saturaba a blanco opaco; 0.02 deja
            // ver a través (la intensidad escala desde esta base en `batches`).
            color_start: [0.94, 0.95, 0.97, 0.02],
            color_end: [0.94, 0.95, 0.97, 0.02],
            gravity: 0.0,
            drag: 0.0,
            turbulence: 0.0,
            cohesion: 0.0,
            ground_y: 0.0, // niebla rasante: la capa se apoya en el suelo (clamp en kernel)
            spin: 0.0,
            wind: [0.4, 0.3],
            volume: [26.0, 14.0, 26.0],
            follow_camera: true,
            billboard_mode: 0,
            intensity,
            soft: true,
            // Banda ancha a propósito: con 0,4 m el cruce contra un muro se lee
            // como un corte duro con forma de pared (sprites de 10–20 m).
            softness: FOG_SOFTNESS_M,
            ground_collision: false,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.0,
            size_end: 1.5,
            stretch: 0.0,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Niebla de emisor de escena: nace en un disco junto al origen y muere por vida.
    /// El clima (`fog(intensity)`) sigue usando volumen de cámara y `follow_camera`.
    pub fn scene_fog() -> Self {
        let mut config = Self::fog(1.0);
        config.follow_camera = false;
        config.volume = [0.0, 0.0, 0.0];
        // Repartir la emisión en un disco ancho: si todas las partículas nacen
        // juntas, el centro se satura a blanco.
        config.radius = 7.0;
        // Columna alta de vapor blanco.
        config.size = 5.0;
        config.size_variation = 0.45;
        config.life = 10.0;
        config.life_variation = 0.25;
        // 8/s × 10 s ≈ 80 vivas: a 16/s eran ~160 billboards enormes sobre el
        // mismo disco y el revealage WBOIT llegaba a ~1 en el centro.
        config.rate = 8.0;
        config.max_particles = 160;
        config.velocity = [0.18, 0.0, 0.12];
        config.wind = [0.22, 0.14];
        config
    }

    /// Preset de lluvia (F2/F6-bis): balística con velocidad terminal, viento y reciclado
    /// en el volumen de cámara. La intensidad (1–10) escala la DENSIDAD vía capacidad y
    /// tasa (reciclan para siempre: saturan el pool, así que solo la capacidad sube el
    /// número de gotas visibles).
    pub fn rain(intensity: f32, fall_multiplier: f32, wind_x: f32) -> Self {
        let intensity = intensity.clamp(1.0, 10.0);
        Self {
            material: MaterialKind::Rain,
            enabled: true,
            origin: [0.0, 0.0, 0.0],
            radius: 0.0,
            velocity: [0.0, -18.0 * fall_multiplier, 0.0], // velocidad terminal de la gota
            spread: 0.5,
            size: 0.035,
            size_variation: 0.35,
            life: 60.0, // reciclado por volumen; la vida es válvula de seguridad
            life_variation: 0.0,
            rate: 300.0 * intensity,
            max_particles: (512.0 * intensity) as u32,
            color_start: [0.72, 0.82, 1.0, 0.34],
            color_end: [0.72, 0.82, 1.0, 0.34],
            gravity: 0.0,
            drag: 0.0,
            turbulence: 0.0,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 0.0,
            wind: [wind_x, 1.0],
            volume: [32.0, 22.0, 32.0],
            follow_camera: true,
            billboard_mode: BILLBOARD_VELOCITY,
            intensity,
            soft: true,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: false,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.0,
            size_end: 1.0,
            stretch: 0.12,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Preset de nieve (F2/F6-bis): caída lenta con flutter sinusoidal + viento,
    /// reciclado en el volumen de cámara. La intensidad (1–10) escala densidad
    /// (capacidad + tasa); `fall_multiplier` y `wind_x` el movimiento.
    pub fn snow(intensity: f32, fall_multiplier: f32, wind_x: f32) -> Self {
        let intensity = intensity.clamp(1.0, 10.0);
        Self {
            material: MaterialKind::Snow,
            enabled: true,
            origin: [0.0, 0.0, 0.0],
            radius: 0.0,
            velocity: [0.0, -1.6 * fall_multiplier, 0.0],
            spread: 0.25,
            size: 0.075,
            size_variation: 0.5,
            life: 90.0,
            life_variation: 0.0,
            rate: 150.0 * intensity,
            max_particles: (384.0 * intensity) as u32,
            color_start: [1.0, 1.0, 1.0, 0.9],
            color_end: [1.0, 1.0, 1.0, 0.9],
            gravity: 0.0,
            drag: 0.0,
            turbulence: 0.0,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 0.35,
            wind: [wind_x, 0.6],
            volume: [30.0, 20.0, 30.0],
            follow_camera: true,
            billboard_mode: 0,
            intensity,
            soft: true,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: true,
            accumulate: true,
            splash: false,
            bounciness: 0.0,
            friction: 0.85,
            size_end: 1.0,
            stretch: 0.0,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Preset de arena (F4): granos finos, sin rebote, fricción alta. El polvo
    /// suspendido vive en el emisor separado `sand_dust()`, no en este pool.
    pub fn sand() -> Self {
        Self {
            material: MaterialKind::Sand,
            enabled: true,
            origin: [0.0, 2.0, 0.0],
            radius: 0.45,
            velocity: [0.8, 0.4, 0.0],
            spread: 1.6,
            size: 0.010,
            size_variation: 0.35,
            life: 1.5,
            life_variation: 0.25,
            rate: 160.0,
            max_particles: 2048,
            color_start: [0.82, 0.66, 0.38, 0.95],
            color_end: [0.72, 0.55, 0.3, 0.0],
            gravity: -9.8,
            drag: 0.35,
            turbulence: 0.15,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 8.0,
            wind: [0.15, 0.05],
            volume: [0.0, 0.0, 0.0],
            follow_camera: false,
            billboard_mode: BILLBOARD_CAMERA,
            intensity: 1.0,
            soft: false,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: true,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.92,
            size_end: 0.006,
            stretch: 0.0,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Segunda capa opcional de arena: polvo suspendido (billboards grandes, alpha
    /// muy bajo). Añadir como emisor extra en el mismo origen; no sustituye a `sand()`.
    #[allow(dead_code)]
    pub fn sand_dust() -> Self {
        Self {
            material: MaterialKind::Sand,
            enabled: true,
            origin: [0.0, 1.4, 0.0],
            radius: 0.7,
            velocity: [0.2, 0.35, 0.1],
            spread: 0.4,
            size: 0.22,
            size_variation: 0.6,
            life: 3.5,
            life_variation: 0.4,
            rate: 40.0,
            max_particles: 256,
            color_start: [0.78, 0.64, 0.42, 0.06],
            color_end: [0.7, 0.58, 0.36, 0.0],
            gravity: 0.15,
            drag: 1.8,
            turbulence: 0.7,
            cohesion: 0.0,
            ground_y: 0.0,
            spin: 0.4,
            wind: [0.55, 0.2],
            volume: [0.0, 0.0, 0.0],
            follow_camera: false,
            billboard_mode: 0,
            intensity: 1.0,
            soft: true,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: false,
            accumulate: false,
            splash: false,
            bounciness: 0.0,
            friction: 0.0,
            size_end: 2.2,
            stretch: 0.0,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Preset de agua (F4): gotas/chorros en stretched billboard; al suelo salpican
    /// con billboard de cámara y un rebote breve.
    pub fn water() -> Self {
        Self {
            material: MaterialKind::Water,
            enabled: true,
            origin: [0.0, 2.2, 0.0],
            radius: 0.12,
            velocity: [0.0, -7.5, 0.0],
            spread: 0.55,
            size: 0.012,
            size_variation: 0.4,
            life: 1.6,
            life_variation: 0.25,
            rate: 280.0,
            max_particles: 1536,
            color_start: [0.62, 0.82, 1.0, 0.25],
            color_end: [0.4, 0.62, 0.88, 0.0],
            gravity: -9.8,
            drag: 0.18,
            turbulence: 0.12,
            cohesion: 0.15,
            ground_y: 0.0,
            spin: 0.0,
            wind: [0.0, 0.0],
            volume: [0.0, 0.0, 0.0],
            follow_camera: false,
            billboard_mode: BILLBOARD_STRETCHED,
            intensity: 1.0,
            soft: true,
            softness: DEFAULT_SOFTNESS_M,
            ground_collision: true,
            accumulate: false,
            splash: true,
            bounciness: 0.04,
            friction: 0.88,
            size_end: 0.02,
            stretch: 0.42,
            light_range: 0.0,
            cast_shadows: false,
            light_enabled: false,
            flicker: 0.0,
        }
    }

    /// Applies only the given keys, sanitizing untrusted values.
    pub fn apply_patch(&mut self, patch: &ParticleEmitterPatch) {
        if let Some(enabled) = patch.enabled {
            self.enabled = enabled;
        }
        if let Some(position) = patch.position.filter(|v| v.iter().all(|x| x.is_finite())) {
            self.origin = position;
        }
        if let Some(value) = patch.radius.filter(|v| v.is_finite()) {
            self.radius = value.max(0.0);
        }
        if let Some(value) = patch.rate.filter(|v| v.is_finite()) {
            self.rate = value.max(0.0);
        }
        if let Some(value) = patch.max_particles {
            self.max_particles = value.max(MIN_PARTICLES);
        }
        if let Some(velocity) = patch.velocity.filter(|v| v.iter().all(|x| x.is_finite())) {
            self.velocity = velocity;
        }
        if let Some(value) = patch.spread.filter(|v| v.is_finite()) {
            self.spread = value.max(0.0);
        }
        if let Some(value) = patch.size.filter(|v| v.is_finite()) {
            self.size = value.max(0.0);
        }
        if let Some(value) = patch.size_variation.filter(|v| v.is_finite()) {
            self.size_variation = value.max(0.0);
        }
        if let Some(value) = patch.life.filter(|v| v.is_finite()) {
            self.life = value.max(0.05);
        }
        if let Some(value) = patch.life_variation.filter(|v| v.is_finite()) {
            self.life_variation = value.max(0.0);
        }
        if let Some(value) = patch.gravity.filter(|v| v.is_finite()) {
            self.gravity = value;
        }
        if let Some(value) = patch.drag.filter(|v| v.is_finite()) {
            self.drag = value.max(0.0);
        }
        if let Some(value) = patch.turbulence.filter(|v| v.is_finite()) {
            self.turbulence = value;
        }
        if let Some(value) = patch.cohesion.filter(|v| v.is_finite()) {
            self.cohesion = value.clamp(0.0, 1.0);
        }
        if let Some(value) = patch.ground_y.filter(|v| v.is_finite()) {
            self.ground_y = value;
        }
        if let Some(value) = patch.spin.filter(|v| v.is_finite()) {
            self.spin = value;
        }
        if let Some(wind) = patch.wind.filter(|v| v.iter().all(|x| x.is_finite())) {
            self.wind = wind;
        }
        if let Some(value) = patch.billboard {
            self.billboard_mode = value.min(2);
        }
        if let Some(value) = patch.intensity.filter(|v| v.is_finite()) {
            self.intensity = value.clamp(0.0, 20.0);
        }
        if let Some(soft) = patch.soft {
            self.soft = soft;
        }
        if let Some(value) = patch.softness.filter(|v| v.is_finite()) {
            self.softness = value.max(0.0);
        }
        if let Some(value) = patch.ground_collision {
            self.ground_collision = value;
        }
        if let Some(value) = patch.accumulate {
            self.accumulate = value;
        }
        if let Some(value) = patch.splash {
            self.splash = value;
        }
        if let Some(value) = patch.bounciness.filter(|v| v.is_finite()) {
            self.bounciness = value.max(0.0);
        }
        if let Some(value) = patch.friction.filter(|v| v.is_finite()) {
            self.friction = value.clamp(0.0, 1.0);
        }
        if let Some(value) = patch.size_end.filter(|v| v.is_finite()) {
            self.size_end = value.max(0.0);
        }
        if let Some(value) = patch.stretch.filter(|v| v.is_finite()) {
            self.stretch = value.max(0.0);
        }
        if let Some(color) = patch.color.filter(|c| c.iter().all(|v| v.is_finite())) {
            self.apply_color(color);
        }
        if let Some(value) = patch.range.filter(|v| v.is_finite()) {
            self.light_range = value.clamp(0.5, 60.0);
        }
        if let Some(value) = patch.cast_shadows {
            self.cast_shadows = value;
        }
        if let Some(value) = patch.light_enabled {
            self.light_enabled = value;
        }
        if let Some(value) = patch.flicker.filter(|v| v.is_finite()) {
            self.flicker = value.clamp(0.0, 1.0);
        }
    }

    fn apply_color(&mut self, color: [f32; 3]) {
        let start_alpha = self.color_start[3];
        let end_alpha = self.color_end[3];
        let old_end = self.color_end;
        let channel = |value: f32| value.clamp(0.0, 1.0);
        let rgb = [channel(color[0]), channel(color[1]), channel(color[2])];
        self.color_start = [rgb[0], rgb[1], rgb[2], start_alpha];
        let ratio = |index: usize| {
            if rgb[index].abs() > 1.0e-4 {
                old_end[index] / rgb[index]
            } else {
                0.65
            }
        };
        self.color_end = [
            rgb[0] * ratio(0),
            rgb[1] * ratio(1),
            rgb[2] * ratio(2),
            end_alpha,
        ];
    }

    /// Parameter map returned by `engine.get_particle_emitter(id)`.
    pub fn script_map(&self) -> serde_json::Value {
        serde_json::json!({
            "enabled": self.enabled,
            "material": self.material.wire(),
            "position": self.origin,
            "radius": self.radius,
            "rate": self.rate,
            "max_particles": self.max_particles,
            "velocity": self.velocity,
            "spread": self.spread,
            "size": self.size,
            "size_variation": self.size_variation,
            "life": self.life,
            "life_variation": self.life_variation,
            "gravity": self.gravity,
            "drag": self.drag,
            "turbulence": self.turbulence,
            "cohesion": self.cohesion,
            "ground_y": self.ground_y,
            "spin": self.spin,
            "wind": self.wind,
            "billboard": self.billboard_mode,
            "intensity": self.intensity,
            "soft": self.soft,
            "softness": self.softness,
            "ground_collision": self.ground_collision,
            "accumulate": self.accumulate,
            "splash": self.splash,
            "bounciness": self.bounciness,
            "friction": self.friction,
            "size_end": self.size_end,
            "stretch": self.stretch,
            "color": [
                self.color_start[0],
                self.color_start[1],
                self.color_start[2],
            ],
            "range": self.light_range,
            "cast_shadows": self.cast_shadows,
            "light_enabled": self.light_enabled,
            "flicker": self.flicker,
        })
    }

    // (fin de presets)
}

/// Fila demo de la plantilla 3D: 0.5 m dentro de la pared este (x=14.5).
pub const PARTICLE_DEMO_X: f32 = 14.5;
/// Cuatro emisores centrados en z=0 (el spawn del jugador), como la fila de
/// interacción: dos a cada lado con el mismo hueco central.
pub const PARTICLE_DEMO_Z0: f32 = -7.6;
pub const PARTICLE_DEMO_Z_STEP: f32 = 2.4;
/// La niebla se aparta al hueco entre el muro este de obstáculos (x≈7.35)
/// y el borde del mapa (x=15), junto al tramo largo del muro.
pub const FOG_DEMO_POSITION: [f32; 3] = [11.2, 0.0, 10.5];
/// Su letrero queda en la entrada del pasillo (donde empieza el muro, z≈5.4).
pub const FOG_DEMO_LABEL_Z: f32 = 5.4;
/// Ids reservados de la fila demo (no chocan con la UI `0x6000…` ni con el clima).
pub const DEMO_EMITTER_ID_BASE: u64 = 0x00D0_0000_0000_0000;
const DEMO_ORIGIN_EPS: f32 = 0.05;
/// Alto de spawn de arena/agua en la fila demo: fracción del Y del preset
/// (2.0 m → 0.40 m, 2.2 m → 0.44 m), casi a ras de suelo.
pub(super) const DEMO_LOW_SPAWN_FACTOR: f32 = 0.2;

pub fn demo_emitter_id(index: usize) -> u64 {
    DEMO_EMITTER_ID_BASE + index as u64
}

pub fn is_demo_emitter_id(id: u64) -> bool {
    let count = particle_demo_slots().len() as u64;
    (DEMO_EMITTER_ID_BASE..DEMO_EMITTER_ID_BASE + count).contains(&id)
}

pub fn is_demo_showcase_pose(material: MaterialKind, origin: [f32; 3]) -> bool {
    particle_demo_slots().iter().any(|slot| {
        slot.config.material == material
            && (slot.config.origin[0] - origin[0]).abs() <= DEMO_ORIGIN_EPS
            && (slot.config.origin[2] - origin[2]).abs() <= DEMO_ORIGIN_EPS
    })
}
pub fn is_demo_showcase_wire(material: &str, origin: [f32; 3], id: u64) -> bool {
    if is_demo_emitter_id(id) {
        return true;
    }
    MaterialKind::from_wire(material).is_some_and(|kind| is_demo_showcase_pose(kind, origin))
}

pub struct ParticleDemoSlot {
    pub config: EmitterConfig,
    pub label: &'static str,
    pub accent: [f32; 3],
}

fn demo_origin(preset_y: f32, index: usize) -> [f32; 3] {
    if index == 4 {
        // Niebla apartada en el pasillo entre muro y borde del mapa.
        return FOG_DEMO_POSITION;
    }
    // El resto se acerca a su letrero (que permanece anclado, ver material_validation).
    const LABEL_GAP: f32 = 0.7;
    [
        PARTICLE_DEMO_X - LABEL_GAP,
        preset_y,
        PARTICLE_DEMO_Z0 + index as f32 * PARTICLE_DEMO_Z_STEP,
    ]
}

pub fn particle_demo_slots() -> [ParticleDemoSlot; 5] {
    let place = |mut config: EmitterConfig, index: usize, label: &'static str, accent: [f32; 3]| {
        config.origin = demo_origin(config.origin[1], index);
        ParticleDemoSlot {
            config,
            label,
            accent,
        }
    };
    // Arena/agua: override solo de la fila demo (spawn bajo); el preset
    // conserva su altura para emisores creados por el usuario.
    let mut sand = EmitterConfig::sand();
    sand.origin[1] *= DEMO_LOW_SPAWN_FACTOR;
    let mut water = EmitterConfig::water();
    water.origin[1] *= DEMO_LOW_SPAWN_FACTOR;
    [
        place(EmitterConfig::fire_demo(), 0, "FIRE", [1.0, 0.48, 0.08]),
        place(EmitterConfig::smoke(), 1, "SMOKE", [0.36, 0.36, 0.40]),
        place(sand, 2, "SAND", [0.82, 0.66, 0.38]),
        place(water, 3, "WATER", [0.40, 0.62, 0.88]),
        place(EmitterConfig::scene_fog(), 4, "FOG", [0.72, 0.78, 0.86]),
    ]
}
