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
/// Bajada mínima entre dos puntos: el cauce nunca queda a nivel.
const FALL_M: f32 = 0.03;
/// Bajada máxima entre dos puntos (seis metros de cauce).
const MAX_FALL_M: f32 = 0.65;
/// Cota mínima ganada por punto aguas arriba de un lago, y su tope: un cauce
/// hundido y casi llano dejaría que el lago remontara y perdiera su nivel.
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
/// Altura sobre la orilla del lago hasta la que el río se funde con él.
const MOUTH_M: f32 = 0.3;
/// Lado de una celda del índice.
const BUCKET_M: f32 = 16.0;

#[derive(Debug, Clone, Copy)]
struct Segment {
    a: Vec2,
    b: Vec2,
    bed_a: f32,
    bed_b: f32,
    width: f32,
    depth: f32,
}

/// Semiancho del cajón del cauce, en anchos de río.
const CHANNEL_BANK: f32 = 1.3;

/// Tramos hasta esta distancia más lejos que el mejor también cuentan.
const BLEND_M: f32 = 4.0;

/// Lecho en un punto a partir de `(distancia al eje, lecho)` de los tramos: una
/// mezcla continua, sin el salto que da quedarse con el más cercano en el
/// interior de las curvas. `None` sin tramos.
pub(crate) fn blend_bed(near: &[(f32, f32)]) -> Option<f32> {
    let least = near.iter().fold(f32::MAX, |least, n| least.min(n.0));
    let (sum, total) = near.iter().fold((0.0, 0.0), |(sum, total), &(away, bed)| {
        let weight = (1.0 - (away - least) / BLEND_M).max(0.0).powi(2);
        (sum + bed * weight, total + weight)
    });
    (total > 0.0).then(|| sum / total)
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
        // El cajón del cauce no puede llegar al fondo del volumen; si acaba en
        // un lago, la desembocadura manda y no puede quedar por encima de su
        // nivel (el terraplén taparía y secaría el vaso).
        let floor = lake.map_or(TERRAIN_FLOOR + river.depth, |level| level + SINK_M);
        let mut bed = f32::MAX;
        let count = river.points.len();
        for i in 0..count {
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
            // Cota mínima que aún deja bajar en todos los puntos que quedan.
            let left = (count - 1 - i) as f32;
            let climb = lake.map_or(0.0, |_| {
                ((left - 1.0).max(0.0) * LAKE_CLIMB_M).min(LAKE_CLIMB_MAX_M)
            });
            let lowest = floor + left * FALL_M + climb;
            bed = (bed - FALL_M).min((ground - SINK_M).max(lowest));
            river.points[i].1 = bed;
        }
        // La última punta ya está dentro del lago: su lecho baja al nivel del
        // agua aunque el terreno de la orilla sea más alto.
        if lake.is_some()
            && let Some(last) = river.points.last_mut()
        {
            last.1 = floor;
        }
        // Sin saltos que derramen el agua: un tramo empinado se reparte aguas
        // arriba, hundiendo el valle.
        for i in (0..river.points.len().saturating_sub(1)).rev() {
            let next = river.points[i + 1].1;
            river.points[i].1 = river.points[i].1.min(next + MAX_FALL_M);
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
                    depth: river.depth,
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
        // Nivel del lago en cuyo vaso cae el punto.
        let mut basin = f32::MIN;
        for (site, level) in &self.lakes {
            if p.distance(site.pos) > site.footprint_reach() * RIM_END {
                continue;
            }
            let t = site.norm_dist(x, z);
            if t < 1.0 {
                basin = basin.max(*level);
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
        // Distancia al eje, lecho y tramo más cercano.
        let mut near: Option<(f32, Segment)> = None;
        let mut beds = Vec::new();
        for &i in indices {
            let s = &self.segments[i as usize];
            let ab = s.b - s.a;
            let t = ((p - s.a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
            let away = p.distance(s.a + ab * t);
            let out = (away - s.width).max(0.0);
            if out >= REACH_M {
                continue;
            }
            let bed = s.bed_a + (s.bed_b - s.bed_a) * t;
            if near.is_none_or(|n| away < n.0) {
                near = Some((away, *s));
            }
            beds.push((away, bed));
            let keep = 1.0 - smoothstep(REACH_M - FADE_M, REACH_M, out);
            lowest = lowest.min(ground - (ground - bed - out * BANK_SLOPE).max(0.0) * keep);
        }
        if let (Some((away, segment)), Some(bed)) = (near, blend_bed(&beds)) {
            let out = (away - segment.width).max(0.0);
            // En el vaso manda el lago, salvo que el río pase por encima.
            if bed > basin + SINK_M + MOUTH_M || basin == f32::MIN {
                // La orilla queda `SINK_M` sobre el lecho, como espera el agua.
                let levee =
                    bed + (out * BANK_SLOPE).min(SINK_M) - (out - LEVEE_M).max(0.0) * BANK_SLOPE;
                lowest = lowest.max(levee);
            }
            // El cajón va en el mapa de alturas: una excavación en volumen
            // dejaría losas y ranuras en las orillas.
            let u = away / (segment.width * CHANNEL_BANK);
            lowest -= segment.depth * (1.0 - u * u).max(0.0);
        }
        lowest.max(TERRAIN_FLOOR)
    }
}
