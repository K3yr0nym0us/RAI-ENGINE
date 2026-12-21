use glam::Vec3;

use crate::engine3d::config_3d::world_bounds::{SKY_SPHERE_RADIUS, WorldBounds3D};

use super::shadow::DEFAULT_LIGHT_COLOR;

/// Margen sobre el suelo (m) para considerar que el sol proyecta sombras.
/// Debajo, el shadow map se capturaría desde el subsuelo y sería inválido.
pub const SUN_SHADOW_HORIZON_MARGIN_M: f32 = 0.5;
/// Radio orbital fijo como fracción de la esfera de cielo: 1600 × 0.85 = 1360 m.
/// El sol queda lejos de cualquier mundo permitido; la diagonal de la caja ya
/// no acorta la órbita cuando cambia la altura o el tamaño del terreno.
const SUN_ORBIT_INSIDE_SKY_FACTOR: f32 = 0.85;
/// Distancia orbital con la que se calibró el tamaño del halo (semidiagonal del
/// mundo por defecto × el factor histórico ≈ 88 m). Solo sirve de referencia
/// para conservar el tamaño ANGULAR del sol con la órbita fija actual.
pub(super) const SUN_HALO_REFERENCE_DISTANCE_M: f32 = 88.0;

/// Un valor de la UI (1000 por tramo) equivale a 1 hora → 1 unidad = 3.6 s.
pub const SUN_CYCLE_SECONDS_PER_UNIT: f32 = 3.6;
/// Valor por defecto de CADA input: 1000 ms de día + 1000 ms de noche = 2000.
pub const SUN_CYCLE_DEFAULT_UI_VALUE: f32 = 1000.0;
/// Duración por defecto de cada tramo en segundos (1 h cada uno → 2 h la vuelta).
pub const DEFAULT_SUN_CYCLE_SEGMENT_SECS: f32 = 3600.0;
/// Punto cardinal por el que SALE el sol (la puesta es el opuesto).
/// Coincide con la rosa de los vientos de `world_bounds.rs`: norte = −Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SunRiseCardinal {
    #[default]
    East,
    North,
    West,
    South,
}

impl SunRiseCardinal {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::East => "east",
            Self::North => "north",
            Self::West => "west",
            Self::South => "south",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "north" => Self::North,
            "west" => Self::West,
            "south" => Self::South,
            _ => Self::East,
        }
    }

    /// Rotación alrededor de Y que lleva el amanecer de +X (Este) al cardinal elegido.
    const fn yaw_radians(self) -> f32 {
        match self {
            Self::East => 0.0,
            Self::North => std::f32::consts::FRAC_PI_2,
            Self::West => std::f32::consts::PI,
            Self::South => -std::f32::consts::FRAC_PI_2,
        }
    }
}

fn rotate_y(v: Vec3, angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    Vec3::new(v.x * c + v.z * s, v.y, -v.x * s + v.z * c)
}

/// Dirección orbital local (antes de aplicar el cardinal): círculo en el plano
/// vertical X-Y, así que el sol llega al punto más bajo justo bajo el centro.
pub(super) fn sun_local_direction(phase: f32) -> Vec3 {
    let a = phase.rem_euclid(1.0) * std::f32::consts::TAU;
    Vec3::new(a.cos(), a.sin(), 0.0)
}

/// Dirección mundial del sol: órbita local girada al cardinal de salida.
pub(super) fn sun_cycle_direction(phase: f32, cardinal: SunRiseCardinal) -> Vec3 {
    rotate_y(sun_local_direction(phase), cardinal.yaw_radians())
}

/// Centro del terreno sobre el suelo: punto al que mira la cámara de luz y
/// centro de la órbita del sol. La altura de la caja no desplaza el ancla:
/// las sombras y el horizonte se miden desde `y = 0`.
pub fn sun_orbit_center(bounds: &WorldBounds3D) -> Vec3 {
    Vec3::new(bounds.center().x, 0.0, bounds.center().z)
}

/// Altura real (m) del icono del sol sobre el suelo (`y = 0`).
/// Es la referencia del horizonte: no depende del radio de la esfera del cielo,
/// que es fijo y mucho mayor que la órbita del sol. Con `dir.y = 0` el sol
/// está exactamente en el horizonte del suelo.
pub fn sun_world_y(bounds: &WorldBounds3D, dir: Vec3, orbit_distance: f32) -> f32 {
    sun_orbit_center(bounds).y + dir.y * orbit_distance
}

/// Fracción del radio orbital que ocupa el crepúsculo por DEBAJO del suelo.
/// 0.20 ≈ 11.5°: el cielo se apaga entre el ocaso y la hora azul, no antes.
pub(super) const TWILIGHT_BAND_FRACTION: f32 = 0.20;

/// Factor de luz diurna [0,1] según la altura real del sol: 1 con el sol sobre
/// el suelo (`y >= 0`), 0 de noche, y el crepúsculo repartido bajo el horizonte.
///
/// La luz directa ya se atenúa con N·L (`sin` de la elevación), así que este
/// factor gobierna el cielo y el ambiente: no debe caer mientras el sol todavía
/// está alto. Con la banda simétrica anterior el cielo perdía la mitad de su
/// brillo en el horizonte y se apagaba en ±4.6°, justo cuando el sol aún se veía.
pub fn day_factor(sun_y: f32, orbit_distance: f32) -> f32 {
    let band = (orbit_distance * TWILIGHT_BAND_FRACTION).max(1.0);
    let t = (1.0 + sun_y / band).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Color de la luz solar según la altura del sol sobre el suelo.
///
/// Se tiñe solo cerca del horizonte: blanco al salir (`local.x > 0`, subiendo)
/// y rojizo al ponerse (`local.x < 0`, bajando).
pub fn sun_color_for_sun_height(sun_y: f32, orbit_distance: f32, local_dir: Vec3) -> Vec3 {
    // Banda estrecha: con el radio fijo de 1360 m, el 0.30 anterior teñía de
    // rojo desde ~400 m de altura (varios grados antes del horizonte).
    // 0.08 ≈ 109 m deja el color neutro casi hasta tocar el suelo.
    let band = (orbit_distance * 0.08).max(1.0);
    let proximity = 1.0 - (sun_y.max(0.0) / band).clamp(0.0, 1.0);
    let warmth = proximity * proximity;
    let sunrise = (local_dir.x > 0.0) as u8 as f32;
    let sunset = 1.0 - sunrise;
    let dawn_tint = Vec3::new(1.0, 1.0, 1.0);
    let dusk_tint = Vec3::new(1.0, 0.42, 0.24);
    let tint = dawn_tint * sunrise + dusk_tint * sunset;
    DEFAULT_LIGHT_COLOR.lerp(tint, warmth * 0.9)
}

/// Versión cómoda para la fase: la rotación del cardinal no cambia `dir.y`,
/// así que la altura se calcula igual con la dirección orbital local.
pub fn sun_color_for_phase(phase: f32, bounds: &WorldBounds3D) -> Vec3 {
    let local = sun_local_direction(phase);
    let distance = sun_orbit_distance_from(bounds);
    sun_color_for_sun_height(sun_world_y(bounds, local, distance), distance, local)
}

/// Fase [0,1) correspondiente a una dirección orbital (inversa de `sun_cycle_direction`).
pub(super) fn sun_phase_from_direction(dir: Vec3, cardinal: SunRiseCardinal) -> f32 {
    let local = rotate_y(dir, -cardinal.yaw_radians());
    local.y.atan2(local.x).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU
}

/// Posición del sol en su órbita para unos límites y una fase dados.
/// Única fuente de verdad: la usan el motor y el generador de escenas nuevas.
pub fn sun_position_from_bounds(
    bounds: &WorldBounds3D,
    phase: f32,
    cardinal: SunRiseCardinal,
) -> Vec3 {
    sun_orbit_center(bounds)
        + sun_cycle_direction(phase, cardinal) * sun_orbit_distance_from(bounds)
}

/// Radio de la órbita del sol: fijo, dentro de la esfera de cielo. Ya no depende
/// del tamaño ni de la diagonal de la caja; `_bounds` se conserva en la firma
/// para no tocar a los callers. Se calcula aparte de `State` para poder
/// comprobarlo sin Vulkan.
pub fn sun_orbit_distance_from(_bounds: &WorldBounds3D) -> f32 {
    SKY_SPHERE_RADIUS * SUN_ORBIT_INSIDE_SKY_FACTOR
}

/// Radio del emisor de halo (m) según la escala del icono y la distancia
/// orbital. Crece con la distancia para conservar el tamaño angular de siempre:
/// a 1360 m un halo de 0.56 m medía apenas unos píxeles y el sol desaparecía
/// aunque estuviera dentro del far plane. La escala del transform sigue
/// pudiendo agrandarlo a voluntad.
pub fn sun_halo_radius_m(scale: f32, orbit_distance: f32) -> f32 {
    let base = (scale.abs() * 0.5 + 0.06).max(0.1);
    let distance = orbit_distance.max(SUN_HALO_REFERENCE_DISTANCE_M);
    base * (distance / SUN_HALO_REFERENCE_DISTANCE_M)
}
