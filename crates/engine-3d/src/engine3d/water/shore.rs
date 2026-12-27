//! Shoreline of one sheet of water: a smooth occupancy field sampled on a
//! half-column lattice and cut by marching squares, so the contour is round
//! instead of following the column grid. The edge thins into a rounded
//! meniscus and drops as a smooth side where it hangs over open air.

use std::collections::{BTreeMap, HashMap, HashSet};

use glam::{Vec2, Vec3};

use crate::engine3d::mesh::Vertex;

use super::floors::{Column, FloorCache};

/// Radius of the smoothing kernel, in columns. Larger rounds more, but a
/// single wet column must stay above `ISO`.
const RADIUS: f32 = 1.6;
/// Field value of the water edge.
const ISO: f32 = 0.45;
/// Field value from which the surface is flat.
const FULL: f32 = 0.9;
/// Height of the rounded lip (m).
const MENISCUS: f32 = 0.1;
/// Rounding of the union of two reach circles, in columns.
const BLEND: f32 = 2.5;
/// Lift of very thin water over its floor, against z-fighting.
const LIFT: f32 = 0.015;
/// Thickness left at the very edge.
const EDGE_FILM: f32 = 0.004;
/// Deepest side face drawn (m).
const MAX_SIDE: f32 = 4.0;
/// Least depth coordinate of the flat surface: below it the ramp is foam.
const BODY_V: f32 = 0.16;
const EDGE_V: f32 = 0.002;
const EPS: f32 = 1.0e-3;

/// Depth tint coordinate, saturating at 1.2 m.
pub(super) fn tint(depth: f32) -> f32 {
    let t = (depth / 1.2).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)).clamp(BODY_V, 0.998)
}

/// One column of water as it is drawn.
#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub level: f32,
    pub floor: f32,
    /// `0..1` while the water arrives or leaves.
    pub occupancy: f32,
}

impl Sample {
    pub fn surface(&self) -> f32 {
        self.level.max(self.floor + LIFT)
    }
}

#[derive(Default)]
pub(super) struct Builder {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, position: [f32; 3], normal: [f32; 3], v: f32) -> u32 {
        self.vertices.push(Vertex {
            position,
            normal,
            uv: [0.5, v],
            tangent: [1.0, 0.0, 0.0, 1.0],
        });
        self.vertices.len() as u32 - 1
    }

    pub fn quad(&mut self, corners: [[f32; 3]; 4], normal: [f32; 3], v: f32) {
        let ids = corners.map(|position| self.vertex(position, normal, v));
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| ids[i]));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Wet,
    /// Solid above the water; `true` when the surface may run into it.
    Wall(bool),
    Open,
}

/// Lattice node in subcell units.
type Node = (i32, i32);
/// Contour point: the inside node and the outside one.
type Edge = (Node, Node);

#[derive(Clone, Copy)]
struct Value {
    field: f32,
    surface: f32,
    floor: f32,
}

#[derive(Clone, Copy)]
enum Point {
    Corner(Node),
    Cut(Edge),
}

/// Circles around the sources that bound the spread of a body on open ground.
/// There the edge is the circle itself, not the columns that fell inside it.
#[derive(Clone)]
pub(super) struct Reach {
    /// Source columns.
    pub centers: Vec<Column>,
    /// Radius in columns.
    pub limit: f32,
}

impl Reach {
    /// Signed distance in columns, positive inside, for a circle set `scale`
    /// times as large.
    fn inside(&self, u: f32, v: f32, scale: f32) -> f32 {
        let distance = self
            .centers
            .iter()
            .map(|&(x, z)| (u - x as f32 - 0.5).hypot(v - z as f32 - 0.5))
            .reduce(|a, b| {
                // Smooth minimum: close circles merge without a sharp notch.
                let h = (0.5 + 0.5 * (b - a) / BLEND).clamp(0.0, 1.0);
                b + (a - b) * h - BLEND * h * (1.0 - h)
            });
        // Columns are inside by their centers: the water ends a bit further.
        distance.map_or(f32::MIN, |d| self.limit * scale + 0.35 - d)
    }

    fn covers(&self, (x, z): Column) -> bool {
        self.centers
            .iter()
            .any(|&(cx, cz)| ((x - cx) as f32).hypot((z - cz) as f32) <= self.limit)
    }
}

/// Circles of a sheet while it flows from the old ones into the new ones.
#[derive(Default)]
pub(super) struct Circles {
    pub now: Vec<Reach>,
    /// Empty when the water is new: the circles grow from the sources.
    pub before: Vec<Reach>,
    /// `0..1`, `1` at rest.
    pub flow: f32,
    /// Columns of the shape being flowed into, arrived or not.
    pub wet: HashSet<Column>,
}

impl Circles {
    fn inside(&self, u: f32, v: f32) -> f32 {
        let of = |set: &[Reach], scale: f32| {
            set.iter()
                .map(|r| r.inside(u, v, scale))
                .fold(f32::MIN, f32::max)
        };
        if self.flow >= 1.0 {
            of(&self.now, 1.0)
        } else if self.before.is_empty() {
            of(&self.now, self.flow)
        } else {
            let before = of(&self.before, 1.0);
            before + (of(&self.now, 1.0) - before) * self.flow
        }
    }
}
pub(super) struct Sheet<'a> {
    pub cells: &'a BTreeMap<Column, Sample>,
    /// Water of every sheet.
    pub all: &'a HashMap<Column, Sample>,
    pub floors: &'a FloorCache,
    pub circles: &'a Circles,
    pub level: f32,
    pub cell_size: f32,
    /// Lattice steps per column: 2 near, 1 far.
    pub steps: i32,
}

#[derive(Clone, Copy)]
struct Side {
    top: Vec3,
    bottom: f32,
    normal: Vec3,
    v: f32,
}

#[derive(Default)]
struct Cache {
    values: HashMap<Node, Value>,
    corners: HashMap<Node, u32>,
    cuts: HashMap<Edge, u32>,
    sides: HashMap<Edge, Side>,
}

impl Sheet<'_> {
    pub fn kind(&self, column: Column) -> Kind {
        if self.cells.contains_key(&column) {
            return Kind::Wet;
        }
        if let Some(other) = self.all.get(&column) {
            return if other.level < self.level - self.cell_size {
                Kind::Open
            } else {
                Kind::Wall(other.floor > self.level + EPS)
            };
        }
        match self.floors.column(column) {
            Some(None) => Kind::Wall(true),
            Some(Some(floor)) if floor > self.level - EPS => Kind::Wall(floor > self.level + 0.005),
            _ => Kind::Open,
        }
    }

    fn value(&self, cache: &mut Cache, node: Node) -> Value {
        if let Some(&value) = cache.values.get(&node) {
            return value;
        }
        let steps = self.steps as f32;
        let (u, v) = (node.0 as f32 / steps, node.1 as f32 / steps);
        let (mut wet, mut total, mut surface, mut floor) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        // Open ground the reach circles do not explain: a drop or a ledge.
        let mut shaped = false;
        let low = |a: f32| (a - 0.5 - RADIUS).ceil() as i32;
        let high = |a: f32| (a - 0.5 + RADIUS).floor() as i32;
        for x in low(u)..=high(u) {
            for z in low(v)..=high(v) {
                let (dx, dz) = (x as f32 + 0.5 - u, z as f32 + 0.5 - v);
                let w = 1.0 - (dx * dx + dz * dz) / (RADIUS * RADIUS);
                if w <= 0.0 {
                    continue;
                }
                let w = w * w * w;
                match self.cells.get(&(x, z)) {
                    Some(sample) => {
                        let k = w * sample.occupancy;
                        total += w;
                        wet += k;
                        surface += k * sample.surface();
                        floor += k * sample.floor;
                    }
                    // Open ground next to the water; farther columns are
                    // usually behind a wall.
                    None if self.kind((x, z)) == Kind::Open && self.touches((x, z)) => {
                        total += w;
                        shaped |= !self.circles.wet.contains(&(x, z))
                            && self.circles.now.iter().any(|r| r.covers((x, z)));
                    }
                    None => {}
                }
            }
        }
        let value = if wet > 0.0 {
            let mut field = wet / total;
            if !shaped && !self.circles.now.is_empty() {
                field = (ISO + self.circles.inside(u, v) * 0.5).clamp(0.0, 1.0);
            }
            Value {
                field,
                surface: surface / wet,
                floor: floor / wet,
            }
        } else {
            Value {
                field: 0.0,
                surface: self.level,
                floor: self.level,
            }
        };
        cache.values.insert(node, value);
        value
    }

    fn touches(&self, (x, z): Column) -> bool {
        (-1..=1).any(|dx| {
            (-1..=1).any(|dz| {
                self.cells.contains_key(&(x + dx, z + dz))
                    // Diagonally, not around the corner of two walls.
                    && (dx == 0
                        || dz == 0
                        || !matches!(self.kind((x + dx, z)), Kind::Wall(_))
                        || !matches!(self.kind((x, z + dz)), Kind::Wall(_)))
            })
        })
    }

    /// Unit direction out of the water at a node.
    fn outward(&self, cache: &mut Cache, (i, j): Node) -> Vec2 {
        let x = self.value(cache, (i - 1, j)).field - self.value(cache, (i + 1, j)).field;
        let z = self.value(cache, (i, j - 1)).field - self.value(cache, (i, j + 1)).field;
        Vec2::new(x, z).normalize_or_zero()
    }

    fn spacing(&self) -> f32 {
        self.cell_size / self.steps as f32
    }

    /// Height and depth coordinate of a point of field `field` next to the
    /// water described by `value`, and how much the lip tilts it.
    fn profile(value: Value, field: f32) -> (f32, f32, f32) {
        let t = ((field - ISO) / (FULL - ISO)).clamp(0.0, 1.0);
        let round = (t * (2.0 - t)).sqrt();
        let depth = value.surface - value.floor;
        let drop = (depth - EDGE_FILM).clamp(0.0, MENISCUS);
        let v = EDGE_V + (tint(depth) - EDGE_V) * t;
        let tilt = (1.0 - round) * (drop / MENISCUS);
        (value.surface - drop * (1.0 - round), v, tilt)
    }

    /// Position, depth coordinate, tilt and outward direction of a point.
    fn place(&self, cache: &mut Cache, point: Point) -> (Vec3, f32, f32, Vec2) {
        let spacing = self.spacing();
        let at = |node: Node| Vec2::new(node.0 as f32, node.1 as f32) * spacing;
        match point {
            Point::Corner(node) => {
                let value = self.value(cache, node);
                let (y, v, tilt) = Self::profile(value, value.field);
                let p = at(node);
                (Vec3::new(p.x, y, p.y), v, tilt, self.outward(cache, node))
            }
            Point::Cut((inside, outside)) => {
                let a = self.value(cache, inside);
                let b = self.value(cache, outside);
                let t = ((a.field - ISO) / (a.field - b.field).max(1.0e-6)).clamp(0.02, 0.98);
                let (y, v, tilt) = Self::profile(a, ISO);
                let p = at(inside).lerp(at(outside), t);
                let out = self
                    .outward(cache, inside)
                    .lerp(self.outward(cache, outside), t)
                    .normalize_or_zero();
                (Vec3::new(p.x, y, p.y), v, tilt, out)
            }
        }
    }

    fn top_vertex(&self, cache: &mut Cache, out: &mut Builder, point: Point) -> u32 {
        let known = match point {
            Point::Corner(node) => cache.corners.get(&node),
            Point::Cut(edge) => cache.cuts.get(&edge),
        };
        if let Some(&id) = known {
            return id;
        }
        let (position, v, tilt, side) = self.place(cache, point);
        let normal = Vec3::new(side.x * tilt, 1.0, side.y * tilt).normalize();
        let id = out.vertex(position.into(), normal.into(), v);
        match point {
            Point::Corner(node) => cache.corners.insert(node, id),
            Point::Cut(edge) => cache.cuts.insert(edge, id),
        };
        id
    }

    /// Side of the water under a contour point.
    fn side_point(&self, cache: &mut Cache, edge: Edge) -> Side {
        if let Some(&known) = cache.sides.get(&edge) {
            return known;
        }
        let (position, _, _, side) = self.place(cache, Point::Cut(edge));
        let value = self.value(cache, edge.0);
        let beyond = Vec2::new(position.x, position.z) + side * 0.6 * self.cell_size;
        let column = (
            (beyond.x / self.cell_size).floor() as i32,
            (beyond.y / self.cell_size).floor() as i32,
        );
        let below = match self.all.get(&column) {
            Some(sample) if sample.surface() < position.y => sample.surface(),
            _ => self.floors.known(column).unwrap_or(value.floor),
        };
        let side = Side {
            top: position,
            bottom: below.clamp(position.y - MAX_SIDE, position.y),
            normal: Vec3::new(side.x, 0.0, side.y).normalize_or(Vec3::X),
            v: tint(value.surface - value.floor),
        };
        cache.sides.insert(edge, side);
        side
    }

    /// The side below a piece of the contour, if it stands over open air.
    fn side(&self, cache: &mut Cache, out: &mut Builder, a: Edge, b: Edge) {
        let ends = [self.side_point(cache, a), self.side_point(cache, b)];
        if ends.iter().all(|s| s.top.y - s.bottom <= 0.03) {
            return;
        }
        let [a, b] = ends.map(|s| {
            let low = [s.top.x, s.bottom, s.top.z];
            (
                out.vertex(s.top.into(), s.normal.into(), s.v),
                out.vertex(low, s.normal.into(), s.v),
            )
        });
        out.indices.extend([a.0, a.1, b.1, a.0, b.1, b.0]);
    }
    fn polygon(&self, cache: &mut Cache, out: &mut Builder, points: &[Point]) {
        if points.len() < 3 {
            return;
        }
        let ids: Vec<u32> = points
            .iter()
            .map(|&p| self.top_vertex(cache, out, p))
            .collect();
        for i in 1..ids.len() - 1 {
            out.indices.extend([ids[0], ids[i], ids[i + 1]]);
        }
        // Two cuts in a row are a piece of the contour.
        for i in 0..points.len() {
            let (Point::Cut(a), Point::Cut(b)) = (points[i], points[(i + 1) % points.len()]) else {
                continue;
            };
            self.side(cache, out, a, b);
        }
    }

    fn subcell(&self, cache: &mut Cache, out: &mut Builder, (i, j): Node) {
        let nodes = [(i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j)];
        let inside = nodes.map(|node| self.value(cache, node).field > ISO);
        let mut points = Vec::with_capacity(6);
        for a in 0..4 {
            let b = (a + 1) % 4;
            if inside[a] {
                points.push(Point::Corner(nodes[a]));
            }
            if inside[a] != inside[b] {
                points.push(Point::Cut(if inside[a] {
                    (nodes[a], nodes[b])
                } else {
                    (nodes[b], nodes[a])
                }));
            }
        }
        // Saddle: two opposite corners, drawn as two triangles.
        if inside[0] == inside[2] && inside[1] == inside[3] && inside[0] != inside[1] {
            if inside[0] {
                self.polygon(cache, out, &[points[0], points[1], points[5]]);
                self.polygon(cache, out, &[points[2], points[3], points[4]]);
            } else {
                self.polygon(cache, out, &[points[0], points[1], points[2]]);
                self.polygon(cache, out, &[points[3], points[4], points[5]]);
            }
            return;
        }
        self.polygon(cache, out, &points);
    }

    /// Draws the shore of the sheet; `done` are the columns already drawn.
    pub fn build(&self, done: &HashSet<Column>, out: &mut Builder) {
        let mut domain: Vec<Column> = self
            .cells
            .keys()
            .flat_map(|&(x, z)| {
                (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz)))
            })
            .filter(|column| !done.contains(column))
            .collect();
        domain.sort_unstable();
        domain.dedup();
        let mut cache = Cache::default();
        let steps = self.steps;
        for (x, z) in domain {
            let kind = self.kind((x, z));
            // Past the corner of two walls.
            if kind == Kind::Open && !self.touches((x, z)) {
                continue;
            }
            for si in 0..steps {
                for sj in 0..steps {
                    if let Kind::Wall(enter) = kind {
                        // Half a column into the wall, up to its center, closes
                        // the gap to solids that do not fill their column.
                        let (dx, dz) = (si * 2 - 1, sj * 2 - 1);
                        let touches = [(dx, 0), (0, dz), (dx, dz)]
                            .iter()
                            .any(|&(a, b)| self.cells.contains_key(&(x + a, z + b)));
                        if !(enter && steps == 2 && touches) {
                            continue;
                        }
                    }
                    self.subcell(&mut cache, out, (x * steps + si, z * steps + sj));
                }
            }
        }
    }
}
