//! Water surface: one quad per shore column, merged rectangles inside, and
//! short sides only where the water stands above open air.

use std::collections::{HashMap, HashSet};

use crate::engine3d::mesh::Vertex;

use super::floors::Column;
use super::solver::WetColumn;
use super::system::WaterSystem;

/// Largest merged rectangle side, in columns.
const MERGE: i32 = 16;
/// Lift of very thin water over its floor, against z-fighting.
const LIFT: f32 = 0.015;
/// Deepest side face drawn (m).
const MAX_SIDE: f32 = 4.0;

#[derive(Default)]
struct Builder {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    min: [f32; 3],
    max: [f32; 3],
}

impl Builder {
    fn quad(&mut self, corners: [[f32; 3]; 4], normal: [f32; 3], depth: [f32; 4]) {
        let base = self.vertices.len() as u32;
        for (position, v) in corners.into_iter().zip(depth) {
            for axis in 0..3 {
                self.min[axis] = self.min[axis].min(position[axis]);
                self.max[axis] = self.max[axis].max(position[axis]);
            }
            self.vertices.push(Vertex {
                position,
                normal,
                uv: [0.5, v],
                tangent: [1.0, 0.0, 0.0, 1.0],
            });
        }
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
}

/// Depth tint coordinate, saturating at 1.2 m.
fn tint(depth: f32) -> f32 {
    let t = (depth / 1.2).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)).clamp(0.002, 0.998)
}

impl WaterSystem {
    /// Cells to draw now: the resting shape, or a blend while flowing into it.
    pub(super) fn visible_cells(&self) -> Vec<WetColumn> {
        let t = self.flow.clamp(0.0, 1.0);
        let mut cells = Vec::new();
        for body in &self.bodies {
            if t >= 1.0 {
                cells.extend_from_slice(&body.cells);
                continue;
            }
            let old: HashMap<Column, f32> =
                body.previous.iter().map(|c| (c.column, c.level)).collect();
            // New columns appear outwards from the old water (or the sources).
            let anchors: Vec<(f32, f32)> = self
                .sources
                .iter()
                .filter(|s| body.sources.contains(&s.id))
                .map(|s| {
                    let (x, z) = s.column(self.cell_size());
                    (x as f32, z as f32)
                })
                .collect();
            let distance = |c: Column| {
                anchors
                    .iter()
                    .map(|&(x, z)| (c.0 as f32 - x).hypot(c.1 as f32 - z))
                    .fold(f32::MAX, f32::min)
            };
            let farthest = body
                .cells
                .iter()
                .map(|c| distance(c.column))
                .fold(1.0, f32::max);
            for cell in &body.cells {
                let level = match old.get(&cell.column) {
                    Some(&from) => from + (cell.level - from) * t,
                    None => {
                        let local = t * 2.0 - distance(cell.column) / farthest;
                        if local <= 0.0 {
                            continue;
                        }
                        cell.floor + (cell.level - cell.floor) * local.min(1.0)
                    }
                };
                cells.push(WetColumn { level, ..*cell });
            }
        }
        cells
    }

    /// Vertices, indices and AABB of the water surface.
    pub fn build_mesh(&self) -> (Vec<Vertex>, Vec<u32>, [f32; 3], [f32; 3]) {
        let cs = self.cell_size();
        let cells = self.visible_cells();
        if cells.is_empty() {
            return (
                vec![Vertex {
                    position: [0.0; 3],
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.5, 0.002],
                    tangent: [1.0, 0.0, 0.0, 1.0],
                }],
                vec![0, 0, 0],
                [0.0; 3],
                [0.0; 3],
            );
        }
        let wet: HashMap<Column, (f32, f32)> = cells
            .iter()
            .map(|c| {
                let surface = c.level.max(c.floor + LIFT);
                (c.column, (surface, c.floor))
            })
            .collect();
        // Dry columns: a wall holds the water, anything else is open ground.
        let open = |column: Column, level: f32| {
            !wet.contains_key(&column)
                && self
                    .floors
                    .known(column)
                    .is_some_and(|floor| floor < level - LIFT)
        };
        let deep_inside = |(x, z): Column, level: f32| {
            (-1..=1).all(|dx| (-1..=1).all(|dz| !open((x + dx, z + dz), level)))
        };
        let mut out = Builder {
            min: [f32::MAX; 3],
            max: [f32::MIN; 3],
            ..Builder::default()
        };

        // Interior columns merge into rectangles of equal level and tint.
        let bucket = |column: &Column| {
            let (level, floor) = wet[column];
            (
                (level * 1000.0).round() as i64,
                (tint(level - floor) * 8.0).round() as i32,
            )
        };
        let mut interior: Vec<Column> = wet
            .iter()
            .filter(|&(&column, &(level, _))| deep_inside(column, level))
            .map(|(&column, _)| column)
            .collect();
        interior.sort_unstable_by_key(|&(x, z)| (z, x));
        let mergeable: HashSet<Column> = interior.iter().copied().collect();
        let mut done: HashSet<Column> = HashSet::new();
        for &(x, z) in &interior {
            if done.contains(&(x, z)) {
                continue;
            }
            let key = bucket(&(x, z));
            let fits = |c: Column, done: &HashSet<Column>| {
                mergeable.contains(&c) && !done.contains(&c) && bucket(&c) == key
            };
            let mut width = 1;
            while width < MERGE && fits((x + width, z), &done) {
                width += 1;
            }
            let mut depth = 1;
            while depth < MERGE && (0..width).all(|i| fits((x + i, z + depth), &done)) {
                depth += 1;
            }
            for i in 0..width {
                for j in 0..depth {
                    done.insert((x + i, z + j));
                }
            }
            let (level, floor) = wet[&(x, z)];
            let (x0, z0) = (x as f32 * cs, z as f32 * cs);
            let (x1, z1) = ((x + width) as f32 * cs, (z + depth) as f32 * cs);
            out.quad(
                [
                    [x0, level, z0],
                    [x0, level, z1],
                    [x1, level, z1],
                    [x1, level, z0],
                ],
                [0.0, 1.0, 0.0],
                [tint(level - floor); 4],
            );
        }

        // Shore columns: corners on open ground move inwards to round the
        // staircase of the grid.
        let corner = |gx: i32, gz: i32, level: f32| -> (f32, f32, f32, f32) {
            let around = [(gx - 1, gz - 1), (gx, gz - 1), (gx - 1, gz), (gx, gz)];
            let mut position = [gx as f32 * cs, gz as f32 * cs];
            let mut center = [0.0f32; 2];
            let (mut count, mut height, mut depth) = (0.0f32, 0.0f32, 0.0f32);
            let mut shore = false;
            for column in around {
                if let Some(&(other, floor)) = wet.get(&column)
                    && (other - level).abs() < cs
                {
                    center[0] += (column.0 as f32 + 0.5) * cs;
                    center[1] += (column.1 as f32 + 0.5) * cs;
                    height += other;
                    depth += other - floor;
                    count += 1.0;
                } else {
                    shore |= open(column, level);
                }
            }
            let count = count.max(1.0);
            if shore {
                for axis in 0..2 {
                    position[axis] += (center[axis] / count - position[axis]) * 0.5;
                }
            }
            let y = if height == 0.0 { level } else { height / count };
            let v = if shore { 0.002 } else { tint(depth / count) };
            (position[0], y, position[1], v)
        };
        let mut shore: Vec<Column> = wet.keys().copied().filter(|c| !done.contains(c)).collect();
        shore.sort_unstable();
        for (x, z) in shore {
            let (level, floor) = wet[&(x, z)];
            let corners = [(x, z), (x, z + 1), (x + 1, z + 1), (x + 1, z)];
            let points = corners.map(|(gx, gz)| corner(gx, gz, level));
            out.quad(
                points.map(|p| [p.0, p.1, p.2]),
                [0.0, 1.0, 0.0],
                points.map(|p| p.3),
            );
            let edges = [
                ((x - 1, z), 0, 1, [-1.0, 0.0, 0.0]),
                ((x, z + 1), 1, 2, [0.0, 0.0, 1.0]),
                ((x + 1, z), 2, 3, [1.0, 0.0, 0.0]),
                ((x, z - 1), 3, 0, [0.0, 0.0, -1.0]),
            ];
            for (neighbor, a, b, normal) in edges {
                if !open(neighbor, floor) {
                    continue;
                }
                let bottom = self
                    .floors
                    .known(neighbor)
                    .unwrap_or(floor)
                    .max(level - MAX_SIDE);
                if level - bottom < 0.1 {
                    continue;
                }
                let (a, b) = (points[a], points[b]);
                out.quad(
                    [
                        [a.0, a.1, a.2],
                        [a.0, bottom, a.2],
                        [b.0, bottom, b.2],
                        [b.0, b.1, b.2],
                    ],
                    normal,
                    [tint(level - floor); 4],
                );
            }
        }
        (out.vertices, out.indices, out.min, out.max)
    }
}
