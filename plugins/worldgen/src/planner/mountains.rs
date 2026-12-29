//! Montañas: las pedidas hasta el tope del tamaño, repartidas por la mitad alta
//! de la rampa del mundo visible. No se escalan con el área generada: fuera no
//! hay más. Sus bases llegan al 60 % del ancho visible (radios de hasta el 30 %).
use glam::Vec2;

use crate::config::WorldGenConfig;
use crate::field::HeightField;
use crate::seed::{Rng, SALT_MOUNTAINS, domain_seed, mix_u32};

use super::rivers::Frame;
use super::shape::SHAPE_VARIANTS;
use super::{FeatureKind, Site};

/// Radio máximo de una montaña respecto al lado visible: 30 % (base del 60 %).
const MAX_RADIUS_SHARE: f32 = crate::scale::MOUNTAIN_BASE_SHARE * 0.5;
/// La más estrecha respecto a la más ancha: todas rondan el tope.
const NARROWEST_SHARE: f32 = 0.85;
/// Separación mínima entre cimas respecto al lado visible. Con bases tan anchas
/// las bases se solapan; las cimas se separan al menos un 30 % del lado.
const APART_SHARE: f32 = 0.30;
/// Franja de las cimas, en fracciones de la cuesta (`u`) y del ancho (`v`).
/// `u` es la mitad alta, sin que la nieve de las cimas baje al desierto.
const U_SPAN: (f32, f32) = (0.6, 0.9);
const V_SPAN: (f32, f32) = (0.1, 0.9);
/// Separación buscada respecto a la de un reparto en rejilla. Es una
/// preferencia blanda: si no cabe, la montaña se acepta igualmente.
const SPREAD: f32 = 0.9;
/// Candidatas por montaña antes de quedarse con una bien apartada.
const CANDIDATES: u32 = 128;
/// Altura de la montaña más alta, como fracción de su cupo.
const TALLEST_SHARE: (f32, f32) = (0.96, 0.99);
/// Alturas del resto: todas claramente por debajo de la más alta y repartidas.
const OTHER_SHARE: (f32, f32) = (0.80, 0.90);
/// Ruido con el que se eligen candidatas: rompe filas y rejillas regulares.
const SCORE_JITTER: (f32, f32) = (0.85, 1.0);

/// Dibujo de la cordillera, distinto según la semilla.
enum Layout {
    /// Dispersión uniforme por toda la franja.
    Scattered,
    /// Agrupaciones irregulares, repartidas a lo largo de la franja.
    Clusters { centers: Vec<Vec2>, spread: Vec2 },
    /// Nube en un costado, con jitter en ambos ejes.
    Side { far: bool },
}

impl Layout {
    fn draw(rng: &mut Rng, count: u32) -> Self {
        // Pocas montañas admiten un costado; muchas se reparten por doquier.
        let pick = if count <= 4 {
            rng.range_i32(0, 2)
        } else {
            rng.range_i32(0, 1)
        };
        match pick {
            0 => Self::Scattered,
            1 => Self::clusters(rng, count),
            _ => Self::Side {
                far: rng.chance(0.5),
            },
        }
    }

    fn clusters(rng: &mut Rng, count: u32) -> Self {
        let groups = (if count <= 1 {
            1
        } else if count <= 3 {
            rng.range_i32(1, 2)
        } else {
            rng.range_i32(2, 3)
        }) as usize;
        let spread_u = if count >= 5 {
            rng.range_f32(0.32, 0.45)
        } else {
            rng.range_f32(0.22, 0.42)
        };
        let spread_v = 0.5 / groups as f32;
        let mut centers = Vec::with_capacity(groups);
        for group in 0..groups {
            let band = (group as f32 + 0.5) / groups as f32;
            let v = (band + rng.range_f32(-0.12, 0.12) / groups as f32).clamp(0.02, 0.98);
            let u = if groups == 1 {
                rng.range_f32(0.0, 1.0)
            } else if group % 2 == 0 {
                rng.range_f32(0.18, 0.32)
            } else {
                rng.range_f32(0.68, 0.82)
            };
            centers.push(Vec2::new(u, v));
        }
        Self::Clusters {
            centers,
            spread: Vec2::new(spread_u, spread_v),
        }
    }

    /// Separación deseable (blanda) entre cimas, a partir del área que cubre
    /// el dibujo. No es un límite: solo guía la elección de candidatas.
    fn spacing(&self, frame: &Frame, count: u32) -> f32 {
        let count = count.max(1) as f32;
        let wide = (V_SPAN.1 - V_SPAN.0) * frame.wide;
        let area = (U_SPAN.1 - U_SPAN.0) * frame.deep * wide;
        let share = match self {
            Self::Scattered => 1.0,
            Self::Clusters { .. } => 0.85,
            Self::Side { .. } => 0.5,
        };
        SPREAD * (area * share / count).sqrt()
    }

    /// Posición `(u, v)` candidata, en fracciones de la franja (`0..1`).
    fn candidate(&self, rng: &mut Rng) -> (f32, f32) {
        let (u01, v01) = match self {
            Self::Scattered => (rng.next_f32(), rng.next_f32()),
            Self::Clusters { centers, spread } => {
                let index = rng.range_i32(0, centers.len() as i32 - 1) as usize;
                let center = centers[index];
                (
                    (center.x + rng.range_f32(-spread.x, spread.x)).clamp(0.0, 1.0),
                    (center.y + rng.range_f32(-spread.y, spread.y)).clamp(0.0, 1.0),
                )
            }
            Self::Side { far } => {
                let v = rng.range_f32(0.0, 0.5);
                (rng.next_f32(), if *far { 1.0 - v } else { v })
            }
        };
        (
            U_SPAN.0 + u01 * (U_SPAN.1 - U_SPAN.0),
            V_SPAN.0 + v01 * (V_SPAN.1 - V_SPAN.0),
        )
    }
}

fn shuffle<T>(rng: &mut Rng, items: &mut [T]) {
    for i in (1..items.len()).rev() {
        let j = rng.range_i32(0, i as i32) as usize;
        items.swap(i, j);
    }
}

pub(super) fn place_mountains(
    config: &WorldGenConfig,
    frame: &Frame,
    base: &HeightField,
) -> Vec<Site> {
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
    let count = count as usize;
    if count == 0 {
        return Vec::new();
    }

    let side = frame.deep.min(frame.wide);
    // El dibujo sorteado primero; si no deja separarlas, uno disperso, y en
    // último caso el zigzag, que siempre las separa.
    let apart = side * APART_SHARE;
    let summits = [&layout, &Layout::Scattered]
        .into_iter()
        .find_map(|layout| scatter_summits(&mut rng, layout, frame, base, count, spacing, apart))
        .unwrap_or_else(|| slotted_summits(&mut rng, frame, count));

    // Radios y alturas naturales, barajadas: el tamaño no sigue el orden de
    // colocación ni la posición en la fila. El ancho sale solo del mundo.
    let widest = side * MAX_RADIUS_SHARE;
    let narrowest = widest * NARROWEST_SHARE;
    let mut radii: Vec<f32> = (0..count)
        .map(|_| rng.range_f32(narrowest, widest))
        .collect();
    shuffle(&mut rng, &mut radii);
    let full = mountains.max_height;
    let top = rng.range_i32(0, count as i32 - 1) as usize;
    let tallest = full * rng.range_f32(TALLEST_SHARE.0, TALLEST_SHARE.1);
    let others = count.saturating_sub(1);
    let mut shares: Vec<f32> = (0..others)
        .map(|rank| {
            if others <= 1 {
                OTHER_SHARE.0
            } else {
                let t = rank as f32 / (others - 1) as f32;
                OTHER_SHARE.0 + (OTHER_SHARE.1 - OTHER_SHARE.0) * t
            }
        })
        .collect();
    shuffle(&mut rng, &mut shares);
    let mut shares = shares.into_iter();
    let mut values = Vec::with_capacity(count);
    for i in 0..count {
        let value = if i == top {
            tallest
        } else {
            full * shares.next().unwrap_or(OTHER_SHARE.0)
        };
        values.push(value);
    }

    // Cada montaña toma una variante distinta; el paso 5 es coprimo con 12.
    let first = rng.range_i32(0, SHAPE_VARIANTS as i32 - 1) as u32;
    (0..count)
        .map(|i| Site {
            kind: FeatureKind::Mountain,
            pos: summits[i],
            radius: radii[i],
            value: values[i],
            ridge: ((first + i as u32 * 5) % SHAPE_VARIANTS) as f32 / SHAPE_VARIANTS as f32
                + 0.5 / SHAPE_VARIANTS as f32,
        })
        .collect()
}

/// Cimas según el dibujo, a `apart` metros como mínimo. `None` si alguna no
/// encontró sitio.
fn scatter_summits(
    rng: &mut Rng,
    layout: &Layout,
    frame: &Frame,
    base: &HeightField,
    count: usize,
    spacing: f32,
    apart: f32,
) -> Option<Vec<Vec2>> {
    let spacing = spacing.max(apart);
    let mut summits: Vec<Vec2> = Vec::with_capacity(count);
    for _ in 0..count {
        let (mut best, mut best_score) = (None::<Vec2>, f32::NEG_INFINITY);
        for _ in 0..CANDIDATES {
            let (u, v) = layout.candidate(rng);
            let p = frame.world(frame.deep * u, frame.wide * v);
            let near = summits.iter().fold(f32::MAX, |n, &s| n.min(s.distance(p)));
            // La atenuación de borde rebaja el macizo junto a los límites del
            // área generada: una cima ahí no nacería con su relieve completo.
            if near < apart || base.edge_fallback(p.x, p.y) < 0.75 {
                continue;
            }
            // Preferencia blanda por la separación objetivo; más allá apenas
            // suma.
            let beyond = (near - spacing).max(0.0);
            let room = near.min(spacing) + beyond * 0.15;
            let score = room * rng.range_f32(SCORE_JITTER.0, SCORE_JITTER.1);
            if score > best_score {
                (best, best_score) = (Some(p), score);
            }
        }
        summits.push(best?);
    }
    Some(summits)
}

/// Reparto garantizado: en zigzag, alternando la fila baja y la alta a lo ancho.
/// Con seis como mucho, todas quedan a unos `0,3` anchos o más.
fn slotted_summits(rng: &mut Rng, frame: &Frame, count: usize) -> Vec<Vec2> {
    let step = (V_SPAN.1 - V_SPAN.0) / count.saturating_sub(1).max(1) as f32;
    let first = usize::from(rng.chance(0.5));
    (0..count)
        .map(|i| {
            let v = if count == 1 {
                rng.range_f32(V_SPAN.0, V_SPAN.1)
            } else {
                V_SPAN.0 + step * i as f32 + rng.range_f32(-0.012, 0.012)
            };
            let row = if (i + first) % 2 == 0 {
                U_SPAN.0
            } else {
                U_SPAN.1
            };
            let u = row + rng.range_f32(-0.008, 0.008);
            frame.world(frame.deep * u, frame.wide * v)
        })
        .collect()
}
