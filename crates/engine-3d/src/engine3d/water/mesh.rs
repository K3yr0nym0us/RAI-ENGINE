//! Water surface: merged rectangles inside, a smooth shoreline around them
//! (see `shore`).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::engine3d::mesh::Vertex;

use super::floors::Column;
use super::shore::{Builder, Circles, Kind, Sample, Sheet, tint};
use super::system::WaterSystem;

/// Largest merged rectangle side, in columns.
const MERGE: i32 = 16;

impl WaterSystem {
    /// Columns to draw now: the resting shape, or a blend while flowing into
    /// it. The occupancy grows outwards so that the contour never jumps.
    pub(super) fn visible_cells(&self) -> BTreeMap<Column, Sample> {
        let t = self.flow.clamp(0.0, 1.0);
        let mut cells = BTreeMap::new();
        for body in &self.bodies {
            let old: HashMap<Column, _> = if t < 1.0 {
                body.previous.iter().map(|c| (c.column, *c)).collect()
            } else {
                HashMap::new()
            };
            // New columns appear outwards from the sources.
            let anchors: Vec<(f32, f32)> = self
                .sources
                .iter()
                .filter(|s| t < 1.0 && body.sources.contains(&s.id))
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
            let farthest = if t < 1.0 {
                body.cells
                    .iter()
                    .map(|c| distance(c.column))
                    .fold(1.0, f32::max)
            } else {
                1.0
            };
            for cell in &body.cells {
                let mut sample = Sample {
                    level: cell.level,
                    floor: cell.floor,
                    occupancy: 1.0,
                };
                if t < 1.0 {
                    match old.get(&cell.column) {
                        Some(from) => sample.level = from.level + (cell.level - from.level) * t,
                        None => {
                            sample.occupancy =
                                (t * 2.0 - distance(cell.column) / farthest).clamp(0.0, 1.0);
                        }
                    }
                }
                if sample.occupancy > 0.0 {
                    cells.insert(cell.column, sample);
                }
            }
            // Water that leaves fades out.
            if t < 1.0 {
                let kept: HashSet<Column> = body.cells.iter().map(|c| c.column).collect();
                for cell in body.previous.iter().filter(|c| !kept.contains(&c.column)) {
                    cells.entry(cell.column).or_insert(Sample {
                        level: cell.level,
                        floor: cell.floor,
                        occupancy: 1.0 - t,
                    });
                }
            }
        }
        cells
    }

    /// Lattice steps per column of the shoreline.
    pub(super) fn shore_steps(&self) -> i32 {
        if self.far { 1 } else { 2 }
    }

    /// Reach circles of the bodies drawn in a sheet.
    fn circles(&self, cells: &BTreeMap<Column, Sample>) -> Circles {
        let mut circles = Circles {
            flow: self.flow.clamp(0.0, 1.0),
            ..Circles::default()
        };
        for body in self
            .bodies
            .iter()
            .filter(|body| body.cells.iter().any(|c| cells.contains_key(&c.column)))
        {
            circles.now.extend(body.reach.clone());
            circles.before.extend(body.previous_reaches.iter().cloned());
            circles.wet.extend(body.cells.iter().map(|c| c.column));
        }
        circles
    }

    /// Vertices, indices and AABB of the water surface.
    pub fn build_mesh(&self) -> (Vec<Vertex>, Vec<u32>, [f32; 3], [f32; 3]) {
        let cs = self.cell_size();
        let all: HashMap<Column, Sample> = self.visible_cells().into_iter().collect();
        let mut out = Builder::default();
        for cells in sheets(&all, cs) {
            let level = cells.values().map(|c| c.level).sum::<f32>() / cells.len() as f32;
            let circles = self.circles(&cells);
            let sheet = Sheet {
                circles: &circles,
                cells: &cells,
                all: &all,
                floors: &self.floors,
                level,
                cell_size: cs,
                steps: self.shore_steps(),
            };
            let done = merge_interior(&sheet, &mut out);
            sheet.build(&done, &mut out);
        }
        if out.indices.is_empty() {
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
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        for vertex in &out.vertices {
            for axis in 0..3 {
                min[axis] = min[axis].min(vertex.position[axis]);
                max[axis] = max[axis].max(vertex.position[axis]);
            }
        }
        (out.vertices, out.indices, min, max)
    }
}

/// Connected water of about the same level.
fn sheets(all: &HashMap<Column, Sample>, cell_size: f32) -> Vec<BTreeMap<Column, Sample>> {
    let mut order: Vec<Column> = all.keys().copied().collect();
    order.sort_unstable();
    let mut seen = HashSet::new();
    let mut sheets = Vec::new();
    for start in order {
        if !seen.insert(start) {
            continue;
        }
        let mut columns = vec![start];
        let mut next = 0;
        while let Some(&(x, z)) = columns.get(next) {
            next += 1;
            let level = all[&(x, z)].level;
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let column = (x + dx, z + dz);
                    if all
                        .get(&column)
                        .is_some_and(|c| (c.level - level).abs() < cell_size)
                        && seen.insert(column)
                    {
                        columns.push(column);
                    }
                }
            }
        }
        sheets.push(columns.into_iter().map(|c| (c, all[&c])).collect());
    }
    sheets
}

/// Columns far from any open edge are flat: draws them as merged rectangles.
fn merge_interior(sheet: &Sheet<'_>, out: &mut Builder) -> HashSet<Column> {
    let cs = sheet.cell_size;
    let flat = |(x, z): Column, level: f32| {
        (-2i32..=2).all(|dx| {
            (-2i32..=2).all(|dz| {
                let column = (x + dx, z + dz);
                match sheet.cells.get(&column) {
                    Some(c) => c.occupancy >= 1.0 && (c.level - level).abs() < 1.0e-4,
                    // Two columns away, a wall in between hides open ground.
                    None => {
                        let between = (x + dx.clamp(-1, 1), z + dz.clamp(-1, 1));
                        matches!(sheet.kind(column), Kind::Wall(_))
                            || (dx.abs().max(dz.abs()) == 2
                                && matches!(sheet.kind(between), Kind::Wall(_)))
                    }
                }
            })
        })
    };
    let mut interior: Vec<Column> = sheet
        .cells
        .iter()
        .filter(|&(&column, c)| flat(column, c.level))
        .map(|(&column, _)| column)
        .collect();
    interior.sort_unstable_by_key(|&(x, z)| (z, x));
    let bucket = |column: Column| {
        let c = sheet.cells[&column];
        (
            (c.surface() * 1000.0).round() as i64,
            (tint(c.surface() - c.floor) * 8.0).round() as i32,
        )
    };
    let mergeable: HashSet<Column> = interior.iter().copied().collect();
    let mut done: HashSet<Column> = HashSet::new();
    for &(x, z) in &interior {
        if done.contains(&(x, z)) {
            continue;
        }
        let key = bucket((x, z));
        let fits = |c: Column, done: &HashSet<Column>| {
            mergeable.contains(&c) && !done.contains(&c) && bucket(c) == key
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
        let c = sheet.cells[&(x, z)];
        let y = c.surface();
        let (x0, z0) = (x as f32 * cs, z as f32 * cs);
        let (x1, z1) = ((x + width) as f32 * cs, (z + depth) as f32 * cs);
        out.quad(
            [[x0, y, z0], [x0, y, z1], [x1, y, z1], [x1, y, z0]],
            [0.0, 1.0, 0.0],
            tint(y - c.floor),
        );
    }
    done
}
