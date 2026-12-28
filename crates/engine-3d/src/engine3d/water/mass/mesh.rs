//! Surface of one tile of mass water: merged rectangles where it is flat, one
//! quad per cell along shores and slopes.

use crate::engine3d::mesh::Vertex;
use crate::engine3d::water::shore::tint;

use super::{MassBody, MassColumn, TILE};

/// Levels closer than this are one sloped surface (river), farther apart they
/// are a fall.
const SLOPE: f32 = 0.6;
/// The same limit per metre of mesh cell, so that the coarse cells of a distant
/// river do not break its slope into flat plates.
const SLOPE_PER_METRE: f32 = 0.2;

/// Largest level difference that is still one surface between cells of `size`.
fn slope_limit(size: f32) -> f32 {
    SLOPE.max(SLOPE_PER_METRE * size)
}
/// Depth under which the tint fades into the foam of the shore.
const SHALLOW: f32 = 0.3;

#[derive(Default)]
pub struct TileMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// Height in millimetres and depth tint in sixteenths.
type Corner = (i32, u8);

#[derive(Clone, Copy, PartialEq)]
struct Cell {
    corners: [Corner; 4],
    flow: [i8; 2],
}

/// Water of a block of `stride` columns.
fn sample(body: &MassBody, (i, j): (i32, i32), stride: i32) -> Option<MassColumn> {
    let mut best: Option<MassColumn> = None;
    for x in 0..stride {
        for z in 0..stride {
            if let Some(c) = body.wet((i * stride + x, j * stride + z))
                && best.is_none_or(|b| c.level > b.level)
            {
                best = Some(c);
            }
        }
    }
    best
}

fn corner(body: &MassBody, (i, j): (i32, i32), stride: i32, level: f32) -> Corner {
    let limit = slope_limit(body.cell * stride as f32);
    let (mut heights, mut depth, mut wet) = (0.0, 0.0, 0u32);
    for (dx, dz) in [(-1, -1), (-1, 0), (0, -1), (0, 0)] {
        if let Some(c) = sample(body, (i + dx, j + dz), stride)
            && (c.level - level).abs() <= limit
        {
            heights += c.level;
            depth += c.level - c.floor;
            wet += 1;
        }
    }
    let height = if wet > 0 { heights / wet as f32 } else { level };
    // Dry neighbours count as no depth: that is the shore.
    let depth = depth * 0.25;
    let v = if depth >= SHALLOW {
        tint(depth)
    } else {
        tint(SHALLOW) * (depth / SHALLOW)
    };
    (
        (height * 1000.0).round() as i32,
        (v * 16.0).round().clamp(0.0, 16.0) as u8,
    )
}

impl TileMesh {
    fn quad(&mut self, points: [[f32; 3]; 4], normal: [f32; 3], v: [u8; 4], flow: [i8; 2]) {
        let tangent = if flow == [0, 0] {
            [1.0, 0.0, 0.0, 1.0]
        } else {
            // Negative handedness tells the shader that the water flows.
            let d = glam::Vec2::new(f32::from(flow[0]), f32::from(flow[1])).normalize();
            [d.x, 0.0, d.y, -1.0]
        };
        let base = self.vertices.len() as u32;
        for (position, v) in points.into_iter().zip(v) {
            self.vertices.push(Vertex {
                position,
                normal,
                uv: [0.5, (f32::from(v) / 16.0).clamp(0.002, 0.998)],
                tangent,
            });
        }
        self.indices
            .extend([0, 1, 2, 0, 2, 3].map(|i: u32| base + i));
    }

    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &self.vertices {
            for axis in 0..3 {
                min[axis] = min[axis].min(v.position[axis]);
                max[axis] = max[axis].max(v.position[axis]);
            }
        }
        (min, max)
    }
}

/// Mesh of the tile `key` with one cell every `stride` columns.
pub(super) fn build(body: &MassBody, key: (i32, i32), stride: i32) -> TileMesh {
    let side = TILE / stride;
    let first = (key.0 * side, key.1 * side);
    let size = body.cell * stride as f32;
    let limit = slope_limit(size);
    let at = |i: i32, j: i32| {
        (
            body.origin[0] + i as f32 * size,
            body.origin[1] + j as f32 * size,
        )
    };
    let height = |corner: Corner| corner.0 as f32 / 1000.0;
    let mut out = TileMesh::default();
    let mut cells: Vec<Option<Cell>> = vec![None; (side * side) as usize];
    for z in 0..side {
        for x in 0..side {
            let (i, j) = (first.0 + x, first.1 + z);
            let own = sample(body, (i, j), stride);
            // A dry cell next to water carries the surface into the bank, where
            // the terrain hides it.
            let Some(water) = own.or_else(|| {
                (-1..=1)
                    .flat_map(|dx| (-1..=1).map(move |dz| (i + dx, j + dz)))
                    .filter_map(|n| sample(body, n, stride))
                    .reduce(|a, b| if a.level >= b.level { a } else { b })
            }) else {
                continue;
            };
            let corners = [(0, 0), (0, 1), (1, 1), (1, 0)]
                .map(|(dx, dz)| corner(body, (i + dx, j + dz), stride, water.level));
            cells[(z * side + x) as usize] = Some(Cell {
                corners,
                flow: water.flow,
            });
            if own.is_none() {
                continue;
            }
            // Sides of the falls.
            let edges = [
                ((-1, 0), 0, 1, [-1.0, 0.0, 0.0]),
                ((0, 1), 1, 2, [0.0, 0.0, 1.0]),
                ((1, 0), 2, 3, [1.0, 0.0, 0.0]),
                ((0, -1), 3, 0, [0.0, 0.0, -1.0]),
            ];
            let points = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)];
            for ((dx, dz), a, b, normal) in edges {
                let Some(below) = sample(body, (i + dx, j + dz), stride) else {
                    continue;
                };
                if below.level >= water.level - limit {
                    continue;
                }
                let top = |k: usize| [points[k].0, height(corners[k]), points[k].1];
                let bottom = |k: usize| [points[k].0, below.level, points[k].1];
                out.quad(
                    [top(a), bottom(a), bottom(b), top(b)],
                    normal,
                    [8; 4],
                    water.flow,
                );
            }
        }
    }

    let mut done = vec![false; cells.len()];
    for z in 0..side {
        for x in 0..side {
            let start = (z * side + x) as usize;
            let Some(cell) = cells[start] else {
                continue;
            };
            if done[start] {
                continue;
            }
            let (mut width, mut depth) = (1, 1);
            if cell.corners.iter().all(|c| *c == cell.corners[0]) {
                let fits = |x: i32, z: i32, done: &[bool]| {
                    let k = (z * side + x) as usize;
                    !done[k] && cells[k] == Some(cell)
                };
                while x + width < side && fits(x + width, z, &done) {
                    width += 1;
                }
                while z + depth < side && (0..width).all(|w| fits(x + w, z + depth, &done)) {
                    depth += 1;
                }
            }
            for i in 0..width {
                for j in 0..depth {
                    done[((z + j) * side + x + i) as usize] = true;
                }
            }
            let (i, j) = (first.0 + x, first.1 + z);
            let points = [
                at(i, j),
                at(i, j + depth),
                at(i + width, j + depth),
                at(i + width, j),
            ];
            let position =
                [0, 1, 2, 3].map(|k| [points[k].0, height(cell.corners[k]), points[k].1]);
            out.quad(
                position,
                [0.0, 1.0, 0.0],
                cell.corners.map(|c| c.1),
                cell.flow,
            );
        }
    }
    out
}
