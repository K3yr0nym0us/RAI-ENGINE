//! Valle de los ríos de la versión 2: el terreno se rebaja hasta un lecho que
//! nunca sube, así que el cauce y su agua bajan de corrido aunque el suelo
//! tenga lomas, erosión o el paso de una cordillera.

use std::collections::HashMap;

use glam::Vec2;

use crate::config::TERRAIN_FLOOR;
use crate::field::smoothstep;
use crate::planner::{FeatureKind, LakeInfo, RiverPath, Site};

/// El lecho queda esto por debajo del suelo que encuentra.
const SINK_M: f32 = 0.5;
/// Bajada mínima entre dos puntos.
const FALL_M: f32 = 0.02;
/// Bajada máxima entre dos puntos (seis metros de cauce).
const MAX_FALL_M: f32 = 0.65;
/// Subida por punto desde la desembocadura en un lago, y su tope.
const LAKE_CLIMB_M: f32 = 0.55;
const LAKE_CLIMB_MAX_M: f32 = 2.2;
/// Subida de las orillas del valle, en metros por metro.
const BANK_SLOPE: f32 = 0.8;
/// Junto al cauce el suelo bajo se rellena para que el agua no se escape, hasta
/// esta distancia y bajando después.
const LEVEE_M: f32 = 8.0;
/// Alcance del rebaje desde el cauce y tramo en que se desvanece.
const REACH_M: f32 = 36.0;
const FADE_M: f32 = 12.0;
/// El borde de un lago llega hasta aquí (en radios de su huella) y se
/// desvanece desde `RIM_FADE`.
const RIM_FADE: f32 = 1.35;
const RIM_END: f32 = 1.8;
/// Lado de una celda del índice.
const BUCKET_M: f32 = 16.0;

#[derive(Debug, Clone, Copy)]
struct Segment {
    a: Vec2,
    b: Vec2,
    bed_a: f32,
    bed_b: f32,
    width: f32,
}

#[derive(Debug, Default)]
pub(crate) struct Valley {
    segments: Vec<Segment>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
    /// Huella de cada lago y su nivel de agua.
    lakes: Vec<(Site, f32)>,
}

/// Fija las cotas del lecho sobre `height` (el terreno sin valle). Un río que
/// acaba en un lago se queda justo por encima de su agua.
pub(crate) fn settle_beds(
    rivers: &mut [RiverPath],
    lakes: &[LakeInfo],
    height: impl Fn(f32, f32) -> f32,
) {
    for river in rivers {
        let Some(&(end, _)) = river.points.last() else {
            continue;
        };
        let lake = lakes
            .iter()
            .find(|lake| lake.pos.distance(end) < lake.radius * 1.3)
            .map(|lake| lake.water_level);
        let floor = lake.map_or(TERRAIN_FLOOR, |level| level + SINK_M);
        let mut bed = f32::MAX;
        for i in 0..river.points.len() {
            let p = river.points[i].0;
            let next = river.points[(i + 1).min(river.points.len() - 1)].0;
            let along = (next - p).normalize_or_zero();
            let across = Vec2::new(-along.y, along.x) * river.width;
            // La orilla más baja manda: el agua no queda colgada.
            let ground = [-1.0, 0.0, 1.0]
                .into_iter()
                .map(|side| {
                    let q = p + across * side;
                    height(q.x, q.y)
                })
                .fold(f32::MAX, f32::min);
            bed = (bed - FALL_M).min((ground - SINK_M).max(floor));
            river.points[i].1 = bed;
        }
        // Sin saltos que derramen el agua: un tramo empinado se reparte aguas
        // arriba, hundiendo el valle.
        for i in (0..river.points.len().saturating_sub(1)).rev() {
            let next = river.points[i + 1].1;
            river.points[i].1 = river.points[i].1.min(next + MAX_FALL_M);
        }
        // Al salir del lago el lecho sube enseguida: un cauce llano y hundido
        // dejaría que el lago remontara y perdiera su nivel.
        if let Some(level) = lake {
            for (from_end, point) in river.points.iter_mut().rev().enumerate() {
                let climb = from_end.saturating_sub(1) as f32 * LAKE_CLIMB_M;
                point.1 = point.1.max(level + SINK_M + climb.min(LAKE_CLIMB_MAX_M));
            }
        }
    }
}

impl Valley {
    pub(crate) fn new(rivers: &[RiverPath], lakes: &[LakeInfo], sites: &[Site]) -> Self {
        let mut valley = Self {
            lakes: sites
                .iter()
                .filter(|site| site.kind == FeatureKind::Lake)
                .filter_map(|site| {
                    let lake = lakes.iter().find(|lake| lake.pos == site.pos)?;
                    Some((*site, lake.water_level))
                })
                .collect(),
            ..Self::default()
        };
        for river in rivers {
            for pair in river.points.windows(2) {
                let segment = Segment {
                    a: pair[0].0,
                    b: pair[1].0,
                    bed_a: pair[0].1,
                    bed_b: pair[1].1,
                    width: river.width,
                };
                let reach = Vec2::splat(segment.width + REACH_M);
                let low = ((segment.a.min(segment.b) - reach) / BUCKET_M).floor();
                let high = ((segment.a.max(segment.b) + reach) / BUCKET_M).floor();
                let index = valley.segments.len() as u32;
                for z in low.y as i32..=high.y as i32 {
                    for x in low.x as i32..=high.x as i32 {
                        valley.buckets.entry((x, z)).or_default().push(index);
                    }
                }
                valley.segments.push(segment);
            }
        }
        valley
    }

    /// Altura `height` ajustada al valle y a los bordes de lago en `(x, z)`.
    pub(crate) fn carve(&self, x: f32, z: f32, height: f32) -> f32 {
        let p = Vec2::new(x, z);
        let mut ground = height;
        let mut wet = false;
        for (site, level) in &self.lakes {
            if p.distance(site.pos) > site.footprint_reach() * RIM_END {
                continue;
            }
            let t = site.norm_dist(x, z);
            if t < 1.0 {
                wet = true;
            } else if t < RIM_END {
                // En ladera la orilla baja quedaría bajo el agua planificada.
                let rim = level + SINK_M - height;
                ground =
                    ground.max(height + rim.max(0.0) * (1.0 - smoothstep(RIM_FADE, RIM_END, t)));
            }
        }
        let key = ((x / BUCKET_M).floor() as i32, (z / BUCKET_M).floor() as i32);
        let Some(indices) = self.buckets.get(&key) else {
            return ground;
        };
        let mut lowest = ground;
        // Distancia a la orilla y lecho del tramo más cercano.
        let mut near = (f32::MAX, 0.0);
        for &i in indices {
            let s = &self.segments[i as usize];
            let ab = s.b - s.a;
            let t = ((p - s.a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
            let out = (p.distance(s.a + ab * t) - s.width).max(0.0);
            if out >= REACH_M {
                continue;
            }
            let bed = s.bed_a + (s.bed_b - s.bed_a) * t;
            if out < near.0 || (out == near.0 && bed < near.1) {
                near = (out, bed);
            }
            let keep = 1.0 - smoothstep(REACH_M - FADE_M, REACH_M, out);
            lowest = lowest.min(ground - (ground - bed - out * BANK_SLOPE).max(0.0) * keep);
        }
        let (out, bed) = near;
        if out < REACH_M && !wet {
            // La orilla queda `SINK_M` sobre el lecho, como espera el agua.
            let levee =
                bed + (out * BANK_SLOPE).min(SINK_M) - (out - LEVEE_M).max(0.0) * BANK_SLOPE;
            lowest = lowest.max(levee);
        }
        lowest.max(TERRAIN_FLOOR)
    }
}
