//! Ríos de la versión 2: entran por la pared alta o por una lateral del mundo
//! visible y bajan a un lago o a la pared baja, rodeando las cimas.
//!
//! El trazado avanza fila a fila cuesta abajo y en cada una solo puede
//! desviarse una columna: serpentea, pero nunca cruza la ladera ni retrocede.
//! Las cotas del lecho se fijan al crear el campo, ya con el terreno final.

use glam::Vec2;

use crate::config::WorldGenConfig;
use crate::field::{LandGrade, PASS_M};
use crate::scale::river_size;
use crate::seed::{Rng, SALT_RIVERS, domain_seed, mix_u32};

use super::{FeatureKind, LakeInfo, RiverPath, Site};

/// Avance cuesta abajo entre dos puntos y ancho de columna (metros).
const ROW_M: f32 = 6.0;
const COLUMN_M: f32 = 4.0;
/// Cuánto asoma el río por fuera de las paredes del mundo visible.
const OVERSHOOT_M: f32 = 6.0;
/// Ríos como mucho: uno por pared.
const MAX_RIVERS: u32 = 3;
/// Trazados que se prueban antes de quedarse con el menos malo. La primera
/// mitad respeta la pared sorteada; la otra solo se usa si ninguno quedó libre.
const ATTEMPTS: u32 = 8;
/// Desvío lateral por metro bajado con que aún se llega a un lago; algo menos
/// de lo que permite la rejilla (`COLUMN_M / ROW_M`).
const LAKE_SLANT: f32 = 0.6;
/// Filas mínimas de un trazado.
const MIN_ROWS: usize = 8;
/// Distancia a una cima, en radios, que el río no debe pisar.
const SUMMIT_KEEP: f32 = 0.65;
/// Coste de pisar lo que no se debe: solo si no hay otro camino.
const BLOCKED: f32 = 1.0e7;

/// Distancia, en radios de la huella, que guardan los demás ríos a un lago ya
/// alimentado: más cerca lo vaciarían por su cauce.
const FED_CLEARANCE: f32 = 1.45;
/// Margen del trazado sobre esa distancia: el suavizado recorta las curvas.
const FED_MARGIN: f32 = 0.3;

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

/// Pared por la que entra un río.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wall {
    High,
    Left,
    Right,
}

/// Corta el trazado nada más entrar en el primer lago que toque: ningún río
/// atraviesa un lago. Devuelve ese lago.
fn end_at_first_lake(sites: &[Site], points: &mut Vec<Vec2>) -> Option<Vec2> {
    let (at, lake) = points.iter().enumerate().find_map(|(at, p)| {
        sites
            .iter()
            .find(|site| site.kind == FeatureKind::Lake && site.norm_dist(p.x, p.y) < 0.8)
            .map(|site| (at, site.pos))
    })?;
    points.truncate(at + 1);
    Some(lake)
}
/// Columnas de una fila a otra del camino más barato.
struct Course<'a> {
    frame: Frame,
    sites: &'a [Site],
    height_at: &'a dyn Fn(f32, f32) -> f32,
    columns: usize,
    width: f32,
    /// Ríos ya trazados.
    rivers: &'a [RiverPath],
}

impl Course<'_> {
    fn v_of(&self, column: usize) -> f32 {
        (column as f32 * COLUMN_M).min(self.frame.wide)
    }

    fn keep(&self, summit: &Site) -> f32 {
        (summit.radius * SUMMIT_KEEP).max(PASS_M + self.width)
    }

    /// Holgura de un punto frente a las cimas: por debajo de `1` las pisa.
    fn summit_room(&self, p: Vec2) -> f32 {
        self.sites
            .iter()
            .filter(|site| site.kind == FeatureKind::Mountain)
            .fold(f32::MAX, |room, site| {
                room.min(p.distance(site.pos) / self.keep(site))
            })
    }
    /// Holgura de un punto: por debajo de `1` pisa una cima o un lago que no
    /// es el de destino.
    fn room(&self, p: Vec2, target_lake: Option<Vec2>) -> f32 {
        self.sites.iter().fold(f32::MAX, |room, site| {
            room.min(match site.kind {
                FeatureKind::Mountain => p.distance(site.pos) / self.keep(site),
                FeatureKind::Lake if target_lake != Some(site.pos) => {
                    site.norm_dist(p.x, p.y) / FED_CLEARANCE
                }
                _ => f32::MAX,
            })
        })
    }
    /// Coste de que el río pise un punto.
    fn cost_at(&self, p: Vec2, target_lake: Option<Vec2>) -> f32 {
        let mut cost = 0.0;
        for site in self.sites {
            match site.kind {
                FeatureKind::Mountain => {
                    // Las faldas se evitan; la cima es casi un muro.
                    let t = site.dome_dist(p.x, p.y);
                    if t < 1.0 {
                        cost += (1.0 - t) * 40.0 + if t < 0.75 { 4000.0 } else { 0.0 };
                    }
                    let near = p.distance(site.pos) / self.keep(site);
                    if near < 1.0 {
                        cost += BLOCKED * (2.0 - near);
                    }
                }
                FeatureKind::Lake
                    if target_lake != Some(site.pos)
                        && site.norm_dist(p.x, p.y) < FED_CLEARANCE + FED_MARGIN =>
                {
                    cost += BLOCKED * 2.0;
                }
                _ => {}
            }
        }
        // Dos cauces juntos a distinta cota se derramarían uno en otro.
        let apart = self.width * 3.0 + 6.0;
        if self.rivers.iter().any(|river| river.distance(p) < apart) {
            cost += BLOCKED * 0.01;
        }
        cost
    }

    /// Punto de entrada `(u, v)` por `wall`, libre de cimas si hay sitio.
    fn entry(&self, rng: &mut Rng, wall: Wall, u_span: (f32, f32)) -> (f32, f32) {
        let Frame { deep, wide, .. } = self.frame;
        let (mut best, mut most) = ((deep, wide * 0.5), -1.0f32);
        for _ in 0..24 {
            let (u, v) = match wall {
                Wall::High => (deep, wide * rng.range_f32(0.1, 0.9)),
                Wall::Left => (deep * rng.range_f32(u_span.0, u_span.1), 0.0),
                Wall::Right => (deep * rng.range_f32(u_span.0, u_span.1), wide),
            };
            let room = self.room(self.frame.world(u, v), None);
            if room > most {
                (best, most) = ((u, v), room);
            }
            if room >= 1.0 {
                break;
            }
        }
        match wall {
            Wall::High => (deep + OVERSHOOT_M, best.1),
            Wall::Left => (best.0, -OVERSHOOT_M),
            Wall::Right => (best.0, wide + OVERSHOOT_M),
        }
    }

    /// Nacimiento desde el que `wall` llega bajando al lago en `(u, v)`.
    fn entry_to(&self, rng: &mut Rng, wall: Wall, (u, v): (f32, f32)) -> Option<(f32, f32)> {
        let Frame { deep, wide, .. } = self.frame;
        if wall == Wall::High {
            // La primera entrada libre de cimas, o la más holgada.
            let (mut best, mut most) = (v, f32::MIN);
            for _ in 0..24 {
                let aside = (deep - u) * rng.range_f32(-0.6, 0.6);
                let entry = (v + aside).clamp(0.0, wide);
                let room = self.summit_room(self.frame.world(deep, entry));
                if room > most {
                    (best, most) = (entry, room);
                }
                if room >= 1.0 {
                    break;
                }
            }
            return Some((deep + OVERSHOOT_M, best));
        }
        let (edge, out) = if wall == Wall::Left {
            (0.0, -OVERSHOOT_M)
        } else {
            (wide, wide + OVERSHOOT_M)
        };
        let drop = ((v - edge).abs() / LAKE_SLANT * 1.1)
            .max(MIN_ROWS as f32 * ROW_M)
            .max(deep * 0.3);
        let from = (u + drop + deep * rng.range_f32(0.0, 0.1)).max(deep * 0.55);
        (from <= deep * 0.95).then_some((from, out))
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
        // En mundos pequeños media rampa no llega a las filas mínimas.
        let least = MIN_ROWS.min((self.frame.deep * 0.5 / ROW_M) as usize + 1);
        if rows < least.max(3) {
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
                let cost = self.cost_at(p, target);
                next[column] = cheapest + cost + off * off + ground * 0.15;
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

/// Un trazado aceptable y el lago en que acaba.
struct Candidate {
    points: Vec<Vec2>,
    lake: Option<Vec2>,
    /// Acaba donde se quería: en su lago, o en el borde si no hay ninguno libre.
    on_target: bool,
    room: f32,
}

impl Candidate {
    /// Primero no pisar cimas ni lagos ajenos, después acabar donde se quería.
    fn beats(&self, other: &Self) -> bool {
        let (clear, other_clear) = (self.room >= 1.0, other.room >= 1.0);
        if clear != other_clear {
            return clear;
        }
        if self.on_target != other.on_target {
            return self.on_target;
        }
        !clear && self.room > other.room
    }
}
/// Traza los ríos; las cotas quedan provisionales (ver `field::valley`).
pub(super) fn plan_rivers(
    config: &WorldGenConfig,
    height_at: &dyn Fn(f32, f32) -> f32,
    lakes: &[LakeInfo],
    sites: &[Site],
    grade: LandGrade,
) -> Vec<RiverPath> {
    if !config.rivers.enabled {
        return Vec::new();
    }
    let frame = Frame::new(grade);
    let size = mix_u32(frame.wide.round() as u32);
    let mut rng = Rng::new(domain_seed(config.seed ^ size, SALT_RIVERS));
    let columns = (frame.wide / COLUMN_M).ceil() as usize + 1;
    let (width, depth) = river_size(config);
    let count = config.rivers.max_count.min(MAX_RIVERS);
    // Qué pared toca a cada río.
    let mut walls = [Wall::High, Wall::Left, Wall::Right];
    for i in [2, 1] {
        walls.swap(i, rng.range_i32(0, i as i32) as usize);
    }
    let mut used: Vec<Vec2> = Vec::new();
    let mut rivers: Vec<RiverPath> = Vec::new();
    for index in 0..count {
        let course = Course {
            frame,
            sites,
            height_at,
            columns,
            width,
            rivers: &rivers,
        };
        let mut chosen: Option<Candidate> = None;
        for attempt in 0..ATTEMPTS {
            let first = attempt < ATTEMPTS / 2;
            if !first && chosen.as_ref().is_some_and(|best| best.room >= 1.0) {
                break;
            }
            let wall = walls[((index + if first { 0 } else { attempt }) % 3) as usize];
            // Cada pared desemboca en su tercio para que no se crucen.
            let band = match wall {
                _ if count == 1 => (0.1, 0.9),
                Wall::Left => (0.05, 0.35),
                Wall::High => (0.35, 0.65),
                Wall::Right => (0.65, 0.95),
            };
            let wanted = frame.wide * rng.range_f32(band.0, band.1);

            // Un río por lago: el libre más cercano a su tercio.
            let target = lakes
                .iter()
                .filter(|lake| !used.contains(&lake.pos))
                .map(|lake| {
                    let (u, v) = frame.local(lake.pos);
                    (u, v, lake.pos)
                })
                // Con sitio por encima para que el cauce baje hasta él.
                .filter(|&(u, ..)| frame.deep - u >= (MIN_ROWS as f32 * ROW_M).min(frame.deep * 0.5))
                .min_by(|a, b| (a.1 - wanted).abs().total_cmp(&(b.1 - wanted).abs()));
            let (from, end_u, end_v, goal) = match target {
                Some((u, v, pos)) => {
                    // La pared alta siempre alcanza.
                    let (wall, from) = match course.entry_to(&mut rng, wall, (u, v)) {
                        Some(from) => (wall, Some(from)),
                        None => (Wall::High, course.entry_to(&mut rng, Wall::High, (u, v))),
                    };
                    let Some(from) = from else {
                        continue;
                    };
                    ((wall, from), u, v, Some((v.clamp(0.0, frame.wide), pos)))
                }
                None => {
                    // Si las primeras fallan, se entra más abajo, lejos de las
                    // cimas, pero siempre en la mitad alta de la pared lateral.
                    let u_span = if first { (0.6, 0.85) } else { (0.52, 0.65) };
                    let from = course.entry(&mut rng, wall, u_span);
                    ((wall, from), -OVERSHOOT_M, wanted, None)
                }
            };
            let (wall, from) = from;
            // Las ondas se alargan con la raíz del mundo: en uno grande caben
            // más curvas y más amplias. Nunca más cortas que seis semianchos,
            // o el cauce ancho las taparía.
            let grown = (frame.wide.min(frame.deep) / 256.0).sqrt();
            let length = (rng.range_f32(70.0, 120.0) * grown).max(width * 6.0);
            let swing = length * rng.range_f32(0.18, 0.24);
            let phase = rng.range_f32(0.0, std::f32::consts::TAU);
            let wave = |u: f32| {
                // Del nacimiento al destino, con meandros por el camino.
                let done = ((from.0 - u) / (from.0 - end_u).max(1.0)).clamp(0.0, 1.0);
                // Los laterales se apartan pronto de su pared.
                let lean = if wall == Wall::High {
                    done
                } else {
                    done.sqrt()
                };
                let line = from.1 + (end_v - from.1) * lean;
                line + swing * (u / length * std::f32::consts::TAU + phase).sin()
            };
            // La columna de las paredes laterales queda fuera de la rejilla.
            let start = (from.0, from.1.clamp(0.0, frame.wide));
            let Some(mut points) = course.trace(start, end_u, goal, wave) else {
                continue;
            };
            if start.1 != from.1 {
                points[0] = frame.world(from.0, from.1);
            }
            let hit = end_at_first_lake(sites, &mut points);
            if points.len() < 2 {
                continue;
            }
            let on_target = hit == goal.map(|g| g.1);
            let room = points
                .iter()
                .fold(f32::MAX, |room, &p| room.min(course.room(p, hit)));
            let candidate = Candidate {
                points,
                lake: hit,
                on_target,
                room,
            };
            let done = room >= 1.0 && on_target;
            if chosen.as_ref().is_none_or(|best| candidate.beats(best)) {
                chosen = Some(candidate);
            }
            if done {
                break;
            }
        }
        let Some(Candidate { points, lake, .. }) = chosen else {
            continue;
        };
        used.extend(lake);
        rivers.push(RiverPath {
            points: points
                .into_iter()
                .map(|p| (p, height_at(p.x, p.y)))
                .collect(),
            width,
            depth,
        });
    }
    rivers
}
