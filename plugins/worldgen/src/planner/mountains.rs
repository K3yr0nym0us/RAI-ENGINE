//! Montañas: exactamente las pedidas, repartidas por la zona alta del mundo
//! visible. No se escalan con el área generada: fuera no hay más.

use glam::Vec2;

use crate::config::WorldGenConfig;
use crate::seed::{Rng, SALT_MOUNTAINS, domain_seed, mix_u32};

use super::rivers::Frame;
use super::{FeatureKind, MASSIF_HEIGHT, MASSIF_SPREAD, Site};

/// Franja de las cimas, en fracciones de la cuesta (`u`) y del ancho (`v`).
const U_SPAN: (f32, f32) = (0.55, 0.95);
const V_SPAN: (f32, f32) = (0.05, 0.95);
/// Más montañas en fila quedarían diminutas.
const LONGEST_CHAIN: u32 = 6;
/// Separación buscada respecto a la que daría un reparto en rejilla.
const SPREAD: f32 = 0.75;
/// Candidatas por montaña antes de quedarse con la más aislada.
const CANDIDATES: u32 = 64;
/// Altura máxima de una montaña estrechada, en radios.
const STEEPEST: f32 = 0.75;

/// Dibujo de la cordillera, distinto según la semilla.
enum Layout {
    Scattered,
    /// Fila oblicua entre dos alturas de la cuesta.
    Chain(f32, f32),
    /// Todas a un costado.
    Side(bool),
    /// Una sola a un costado y el resto al otro.
    Loner(bool),
}

impl Layout {
    fn draw(rng: &mut Rng, count: u32) -> Self {
        match rng.range_i32(0, 3) {
            1 if (2..=LONGEST_CHAIN).contains(&count) => Self::Chain(
                rng.range_f32(U_SPAN.0, U_SPAN.1),
                rng.range_f32(U_SPAN.0, U_SPAN.1),
            ),
            2 => Self::Side(rng.chance(0.5)),
            3 => Self::Loner(rng.chance(0.5)),
            _ => Self::Scattered,
        }
    }

    fn spacing(&self, frame: &Frame, count: u32) -> f32 {
        let count = count.max(1) as f32;
        let wide = (V_SPAN.1 - V_SPAN.0) * frame.wide;
        let area = (U_SPAN.1 - U_SPAN.0) * frame.deep * wide;
        SPREAD
            * match self {
                Self::Scattered => (area / count).sqrt(),
                Self::Chain(..) => wide / count,
                Self::Side(_) | Self::Loner(_) => (area * 0.5 / count).sqrt(),
            }
    }

    /// Posición `(u, v)` candidata para la montaña `index`.
    fn candidate(&self, rng: &mut Rng, index: u32) -> (f32, f32) {
        let u = rng.range_f32(U_SPAN.0, U_SPAN.1);
        let mirror = |v: f32, far: bool| if far { 1.0 - v } else { v };
        match *self {
            Self::Scattered => (u, rng.range_f32(V_SPAN.0, V_SPAN.1)),
            Self::Chain(from, to) => {
                let t = rng.next_f32();
                let jitter = rng.range_f32(-0.05, 0.05);
                (
                    (from + (to - from) * t + jitter).clamp(U_SPAN.0, U_SPAN.1),
                    V_SPAN.0 + (V_SPAN.1 - V_SPAN.0) * t,
                )
            }
            Self::Side(far) => (u, mirror(rng.range_f32(V_SPAN.0, 0.5), far)),
            Self::Loner(far) => {
                let v = if index == 0 {
                    rng.range_f32(V_SPAN.0, 0.25)
                } else {
                    rng.range_f32(0.55, V_SPAN.1)
                };
                (u, mirror(v, far))
            }
        }
    }
}

pub(super) fn place_mountains(config: &WorldGenConfig, frame: &Frame) -> Vec<Site> {
    let mountains = &config.mountains;
    let count = if mountains.base.enabled {
        mountains.base.max_count
    } else {
        0
    };
    // El tamaño entra en la semilla: la misma no repite el dibujo a otra escala.
    let size = mix_u32(frame.wide.round() as u32);
    let mut rng = Rng::new(domain_seed(config.seed ^ size, SALT_MOUNTAINS));
    let layout = Layout::draw(&mut rng, count);
    let spacing = layout.spacing(frame, count);

    let mut summits: Vec<Vec2> = Vec::new();
    for i in 0..count {
        let (mut best, mut apart) = (Vec2::ZERO, -1.0f32);
        for _ in 0..CANDIDATES {
            let (u, v) = layout.candidate(&mut rng, i);
            let p = frame.world(frame.deep * u, frame.wide * v);
            let near = summits.iter().fold(f32::MAX, |n, s| n.min(s.distance(p)));
            if near > apart {
                (best, apart) = (p, near);
            }
            if near >= spacing {
                break;
            }
        }
        summits.push(best);
    }

    summits
        .iter()
        .enumerate()
        .map(|(i, &pos)| {
            let drawn =
                rng.range_f32(mountains.base.min_size, mountains.base.max_size) * MASSIF_SPREAD;
            // La falda no pasa de la cima vecina: cada una se ve aparte.
            let nearest = summits
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .fold(f32::MAX, |n, (_, s)| n.min(s.distance(pos)));
            let radius = drawn.min(nearest);
            let mut full = mountains.max_height * MASSIF_HEIGHT;
            if radius < drawn {
                full = full.min(radius * STEEPEST);
            }
            // Una manda; las demás quedan claramente por debajo.
            let share = if i == 0 {
                rng.range_f32(0.9, 1.0)
            } else {
                rng.range_f32(0.55, 0.85)
            };
            Site {
                kind: FeatureKind::Mountain,
                pos,
                radius,
                value: full * share,
                ridge: rng.range_f32(0.88, 1.0),
            }
        })
        .collect()
}
