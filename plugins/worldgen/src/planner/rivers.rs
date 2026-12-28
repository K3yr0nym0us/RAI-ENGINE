//! Ríos de la versión 2: bajan de la pared alta del mundo visible a un lago o
//! a la pared baja, por el paso que deja la cordillera.
//!
//! El trazado avanza fila a fila cuesta abajo y en cada una solo puede
//! desviarse una columna: serpentea, pero nunca cruza la ladera ni retrocede.
//! Las cotas del lecho se fijan al crear el campo, ya con el terreno final.

use glam::Vec2;

use crate::config::WorldGenConfig;
use crate::field::LandGrade;
use crate::scale::{fed_lake_radius, river_size};
use crate::seed::{Rng, SALT_RIVERS, domain_seed};

use super::{FeatureKind, LakeInfo, RiverPath, Site};

/// Avance cuesta abajo entre dos puntos y ancho de columna (metros).
const ROW_M: f32 = 6.0;
const COLUMN_M: f32 = 4.0;
/// Cuánto asoma el río por fuera de las paredes del mundo visible.
const OVERSHOOT_M: f32 = 6.0;
/// Ríos como mucho: el paso es uno y el resto nace en las paredes laterales.
const MAX_RIVERS: u32 = 3;

/// Distancia, en radios de la huella, que guardan los demás ríos a un lago ya
/// alimentado: más cerca lo vaciarían por su cauce.
const FED_CLEARANCE: f32 = 1.9;

/// Ejes del mundo visible respecto a la rampa: `u` sube (0 en la pared baja),
/// `v` la cruza.
#[derive(Debug, Clone, Copy)]
pub(super) struct Frame {
    center: Vec2,
    up: Vec2,
    side: Vec2,
    pub deep: f32,
    pub wide: f32,
}

impl Frame {
    pub(super) fn new(grade: LandGrade) -> Self {
        let (origin, size) = grade.visible_rect();
        let up = grade.high_dir();
        let (deep, wide) = if up.x != 0.0 {
            (size.x, size.y)
        } else {
            (size.y, size.x)
        };
        Self {
            center: origin + size * 0.5,
            up,
            side: Vec2::new(up.y.abs(), up.x.abs()),
            deep,
            wide,
        }
    }

    pub(super) fn world(&self, u: f32, v: f32) -> Vec2 {
        self.center + self.up * (u - self.deep * 0.5) + self.side * (v - self.wide * 0.5)
    }

    fn local(&self, p: Vec2) -> (f32, f32) {
        let d = p - self.center;
        (
            d.dot(self.up) + self.deep * 0.5,
            d.dot(self.side) + self.wide * 0.5,
        )
    }
}

/// Posición `v` del paso de la cordillera, o `None` sin ríos.
pub(super) fn pass_lane(config: &WorldGenConfig, frame: &Frame) -> Option<f32> {
    if !config.rivers.enabled || config.rivers.max_count == 0 {
        return None;
    }
    let mut rng = Rng::new(domain_seed(config.seed, SALT_RIVERS));
    Some(frame.wide * (0.5 + rng.range_f32(-0.08, 0.08)))
}

fn keeps_clear(lake: &Site, points: &[(Vec2, f32)]) -> bool {
    points
        .iter()
        .all(|(p, _)| lake.norm_dist(p.x, p.y) >= FED_CLEARANCE)
}

/// Coste de que el río pise un punto.
fn cost_at(p: Vec2, sites: &[Site], target_lake: Option<Vec2>) -> f32 {
    let mut cost = 0.0;
    for site in sites {
        match site.kind {
            FeatureKind::Mountain => {
                let t = site.dome_dist(p.x, p.y);
                if t < 1.0 {
                    // Las faldas se evitan; la parte alta es casi un muro.
                    cost += (1.0 - t) * 40.0 + if t < 0.75 { 4000.0 } else { 0.0 };
                }
            }
            FeatureKind::Lake
                if target_lake != Some(site.pos) && site.norm_dist(p.x, p.y) < 1.3 =>
            {
                cost += 600.0;
            }
            _ => {}
        }
    }
    cost
}

/// Columnas de una fila a otra del camino más barato.
struct Course<'a> {
    frame: Frame,
    sites: &'a [Site],
    height_at: &'a dyn Fn(f32, f32) -> f32,
    columns: usize,
}

impl Course<'_> {
    fn v_of(&self, column: usize) -> f32 {
        (column as f32 * COLUMN_M).min(self.frame.wide)
    }

    /// Camino de `from` (`u`, `v`) a la fila `end_u`; `goal` fija la columna
    /// final. `wave` es el `v` preferido a cada `u`.
    fn trace(
        &self,
        from: (f32, f32),
        end_u: f32,
        goal: Option<(f32, Vec2)>,
        wave: impl Fn(f32) -> f32,
    ) -> Option<Vec<Vec2>> {
        let rows = ((from.0 - end_u) / ROW_M).ceil() as usize + 1;
        if rows < 8 {
            return None;
        }
        let step = (from.0 - end_u) / (rows - 1) as f32;
        let u_of = |row: usize| from.0 - step * row as f32;
        let column_of = |v: f32| ((v / COLUMN_M).round().max(0.0) as usize).min(self.columns - 1);
        let target = goal.map(|g| g.1);
        let mut total = vec![f32::INFINITY; self.columns];
        total[column_of(from.1)] = 0.0;
        let mut back = vec![0usize; rows * self.columns];
        for row in 1..rows {
            let u = u_of(row);
            let mut next = vec![f32::INFINITY; self.columns];
            for column in 0..self.columns {
                let (cheapest, parent) = [column.wrapping_sub(1), column, column + 1]
                    .into_iter()
                    .filter(|&c| c < self.columns)
                    .map(|c| (total[c] + if c == column { 0.0 } else { 0.5 }, c))
                    .fold(
                        (f32::INFINITY, column),
                        |a, b| if b.0 < a.0 { b } else { a },
                    );
                if !cheapest.is_finite() {
                    continue;
                }
                let v = self.v_of(column);
                let p = self.frame.world(u, v);
                let off = (v - wave(u)) / 20.0;
                // Busca el terreno bajo y sigue su serpenteo.
                let ground = (self.height_at)(p.x, p.y);
                next[column] =
                    cheapest + cost_at(p, self.sites, target) + off * off + ground * 0.15;
                back[row * self.columns + column] = parent;
            }
            total = next;
        }
        let mut column = match goal {
            Some((v, _)) => column_of(v),
            None => (0..self.columns).min_by(|&a, &b| total[a].total_cmp(&total[b]))?,
        };
        if !total[column].is_finite() {
            return None;
        }
        let mut columns = vec![0; rows];
        for row in (0..rows).rev() {
            columns[row] = column;
            column = back[row * self.columns + column];
        }
        let mut v: Vec<f32> = columns.iter().map(|&c| self.v_of(c)).collect();
        // Sin los codos de la rejilla.
        for _ in 0..2 {
            let before = v.clone();
            for i in 1..rows - 1 {
                v[i] = (before[i - 1] + 2.0 * before[i] + before[i + 1]) * 0.25;
            }
        }
        Some(
            v.into_iter()
                .enumerate()
                .map(|(row, v)| self.frame.world(u_of(row), v))
                .collect(),
        )
    }
}

/// Traza los ríos; las cotas quedan provisionales (ver `field::valley`).
pub(super) fn plan_rivers(
    config: &WorldGenConfig,
    height_at: &dyn Fn(f32, f32) -> f32,
    lakes: &mut [LakeInfo],
    sites: &mut [Site],
    grade: LandGrade,
) -> Vec<RiverPath> {
    let frame = Frame::new(grade);
    let Some(lane) = pass_lane(config, &frame) else {
        return Vec::new();
    };
    let mut rng = Rng::new(domain_seed(config.seed, SALT_RIVERS).wrapping_add(1));
    let columns = (frame.wide / COLUMN_M).ceil() as usize + 1;
    let (width, depth) = river_size(config);
    let mut used: Vec<Vec2> = Vec::new();
    let mut rivers = Vec::new();
    for index in 0..config.rivers.max_count.min(MAX_RIVERS) {
        // El primero entra por la pared alta, por el paso; los demás por las
        // paredes laterales, bajo la cordillera.
        let from = if index == 0 {
            (frame.deep + OVERSHOOT_M, lane)
        } else {
            let wall = if index % 2 == 1 {
                -OVERSHOOT_M
            } else {
                frame.wide + OVERSHOOT_M
            };
            (frame.deep * rng.range_f32(0.45, 0.55), wall)
        };
        // Un lago de la zona baja al que se llegue bajando.
        let lake = lakes
            .iter()
            .filter(|lake| !used.contains(&lake.pos))
            // Ni uno junto al que ya pasa otro río.
            .filter(|lake| {
                sites
                    .iter()
                    .filter(|site| site.kind == FeatureKind::Lake && site.pos == lake.pos)
                    .all(|site| {
                        let mut fed = *site;
                        fed.radius = fed_lake_radius(config, site.radius, width);
                        rivers
                            .iter()
                            .all(|river: &RiverPath| keeps_clear(&fed, &river.points))
                    })
            })
            .filter_map(|lake| {
                let (u, v) = frame.local(lake.pos);
                let reachable = u > 0.0
                    && u < frame.deep * 0.5
                    && (0.0..=frame.wide).contains(&v)
                    && (v - from.1).abs() < (from.0 - u) * if index == 0 { 0.6 } else { 0.35 };
                reachable.then_some((u, v, lake.pos))
            })
            .min_by(|a, b| (a.1 - from.1).abs().total_cmp(&(b.1 - from.1).abs()));
        let (end_u, end_v, goal) = match lake {
            Some((u, v, pos)) => (u, v, Some((v, pos))),
            None => {
                let v = if index == 0 {
                    lane + rng.range_f32(-0.2, 0.2) * frame.wide
                } else {
                    // Los laterales bajan cerca de su pared.
                    let inward = frame.wide * rng.range_f32(0.1, 0.25);
                    if from.1 < 0.0 {
                        inward
                    } else {
                        frame.wide - inward
                    }
                };
                (-OVERSHOOT_M, v, None)
            }
        };
        let swing = rng.range_f32(14.0, 26.0);
        let length = rng.range_f32(70.0, 120.0);
        let phase = rng.range_f32(0.0, std::f32::consts::TAU);
        let wave = |u: f32| {
            // Del nacimiento al destino, con meandros por el camino.
            let done = ((from.0 - u) / (from.0 - end_u).max(1.0)).clamp(0.0, 1.0);
            // Los laterales se apartan pronto de su pared.
            let lean = if index == 0 { done } else { done.sqrt() };
            let line = from.1 + (end_v - from.1) * lean;
            line + swing * (u / length * std::f32::consts::TAU + phase).sin()
        };
        // El lago que lo recibe crece con el ancho del río.
        if let Some((_, pos)) = goal {
            for site in sites.iter_mut().filter(|site| site.pos == pos) {
                if site.kind == FeatureKind::Lake {
                    site.radius = fed_lake_radius(config, site.radius, width);
                }
            }
            for lake in lakes.iter_mut().filter(|lake| lake.pos == pos) {
                lake.radius = fed_lake_radius(config, lake.radius, width);
            }
        }
        let course = Course {
            frame,
            sites,
            height_at,
            columns,
        };
        // La columna de las paredes laterales queda fuera de la rejilla.
        let start = (from.0, from.1.clamp(0.0, frame.wide));
        let Some(mut points) = course.trace(start, end_u, goal, wave) else {
            continue;
        };
        if start.1 != from.1 {
            points[0] = frame.world(from.0, from.1);
        }
        let drains = sites.iter().any(|site| {
            site.kind == FeatureKind::Lake
                && used.contains(&site.pos)
                && points
                    .iter()
                    .any(|p| site.norm_dist(p.x, p.y) < FED_CLEARANCE)
        });
        if drains {
            continue;
        }
        if let Some((_, pos)) = goal {
            used.push(pos);
            let shore = sites
                .iter()
                .find(|site| site.kind == FeatureKind::Lake && site.pos == pos);
            if let Some(site) = shore
                && let Some(entry) = points.iter().position(|p| site.norm_dist(p.x, p.y) < 0.8)
            {
                points.truncate(entry + 1);
            }
        }
        rivers.push(RiverPath {
            points: points
                .into_iter()
                .map(|p| (p, height_at(p.x, p.y)))
                .collect(),
            width,
            depth,
            ..RiverPath::default()
        });
    }
    rivers
}
