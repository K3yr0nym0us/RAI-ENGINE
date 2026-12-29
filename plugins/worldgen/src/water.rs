//! Where the water of the generated lakes and rivers rests.
//!
//! Lakes are flat at their planned level. Rivers descend as a
//! continuous slope (there is no flow simulation). Nothing spills: a lake with a
//! low rim ends at the rim height, and a river stretch is lowered until no
//! column stands next to open ground below its surface.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use glam::Vec2;
use rai_plugin_api::{WORLDGEN_WATER_MAX_COLUMNS, WgWaterColumn};

use crate::config::WorldGenConfig;
use crate::field::{DensityField, blend_bed};
use crate::planner::{FeatureKind, POOL_DEPTH, POOL_FREEBOARD};

/// Column side (m) of worlds up to [`FINE_WORLD`].
const CELL: f32 = 1.0;
/// Column side of larger worlds, to keep the column count bounded.
const COARSE_CELL: f32 = 2.0;
const FINE_WORLD: f32 = 1024.0;
/// River surface below the bank line of its channel (m).
const RIVER_FREEBOARD: f32 = 0.6;
/// Half band of a river in multiples of its half width.
const RIVER_BAND: f32 = 1.3;
/// Shallower columns are dry.
const MIN_DEPTH: f32 = 0.05;
/// Largest drop of a river between neighbouring columns (m). Below the depth at
/// which a dried neighbour would leave the edge of the water in the air.
const MAX_STEP: f32 = 0.2;
/// How far past its footprint a lake may spread before it counts as spilling.
const LAKE_PAD: f32 = 16.0;
/// Deepest floor looked for under the terrain surface (cave mouths).
const MAX_DEPTH: f32 = 24.0;

/// Water of a world.
#[derive(Debug, Clone, Default)]
pub struct WaterColumns {
    pub cell_size: f32,
    /// Wet columns, sorted by `(x, z)`.
    pub columns: Vec<WgWaterColumn>,
    /// The column limit left part of the water out.
    pub truncated: bool,
}

impl WaterColumns {
    /// Whether the column over `(x, z)`, in plugin coordinates, holds water.
    #[must_use]
    pub fn is_wet(&self, x: f32, z: f32) -> bool {
        if self.columns.is_empty() {
            return false;
        }
        let at = (
            (x / self.cell_size).floor() as i32,
            (z / self.cell_size).floor() as i32,
        );
        self.columns
            .binary_search_by_key(&at, |column| (column.x, column.z))
            .is_ok()
    }

    /// Distance from `(x, z)` to the water, looking no farther than `reach`
    /// (`f32::MAX` beyond it). `skip` leaves out columns by their centre.
    pub(crate) fn distance(&self, x: f32, z: f32, reach: f32, skip: impl Fn(Vec2) -> bool) -> f32 {
        let cell = self.cell_size;
        if self.columns.is_empty() || cell <= 0.0 {
            return f32::MAX;
        }
        let span =
            |v: f32| ((v - reach) / cell).floor() as i32..=((v + reach) / cell).floor() as i32;
        let point = Vec2::new(x, z);
        let mut nearest = f32::MAX;
        for ix in span(x) {
            for iz in span(z) {
                let low = Vec2::new(ix as f32, iz as f32) * cell;
                let away = point.distance(point.clamp(low, low + cell));
                let center = low + cell * 0.5;
                if away < nearest.min(reach) && self.is_wet(center.x, center.y) && !skip(center) {
                    nearest = away;
                }
            }
        }
        nearest
    }
}

/// Per column: distance to the axis, bed height and flow of each stretch that
/// reaches it.
type Reached = HashMap<(i32, i32), Vec<(f32, f32, Vec2)>>;

#[derive(Clone, Copy)]
struct Cell {
    floor: f32,
    /// Below `floor + MIN_DEPTH` the column is dry.
    level: f32,
    lake: bool,
    flow: Vec2,
}

impl Cell {
    fn wet(self) -> bool {
        self.level >= self.floor + MIN_DEPTH
    }
}

struct Grid<'a> {
    field: &'a DensityField,
    cell: f32,
    cells: HashMap<(i32, i32), Cell>,
    /// Columns of the world, `(x, z)`.
    size: (i32, i32),
    truncated: bool,
}

impl Grid<'_> {
    fn inside(&self, (x, z): (i32, i32)) -> bool {
        x >= 0 && z >= 0 && x < self.size.0 && z < self.size.1
    }

    fn center(&self, (x, z): (i32, i32)) -> Vec2 {
        Vec2::new(x as f32 + 0.5, z as f32 + 0.5) * self.cell
    }

    /// Highest solid point of the column, ignoring what hangs above it.
    fn floor(&self, column: (i32, i32)) -> f32 {
        let p = self.center(column);
        let surface = self.field.height_at(p.x, p.y);
        let solid = |y: f32| self.field.density_with_surface(p.x, y, p.y, surface) > 0.0;
        let (step, mut y) = (0.5, surface + 0.5);
        while y > surface - MAX_DEPTH && !solid(y) {
            y -= step;
        }
        if !solid(y) {
            return y;
        }
        let (mut low, mut high) = (y, y + step);
        for _ in 0..5 {
            let mid = (low + high) * 0.5;
            if solid(mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
        low
    }

    /// Cell of a column, evaluating its floor on the first visit.
    fn cell(&mut self, column: (i32, i32)) -> Option<Cell> {
        if let Some(&cell) = self.cells.get(&column) {
            return Some(cell);
        }
        if self.cells.len() >= WORLDGEN_WATER_MAX_COLUMNS {
            self.truncated = true;
            return None;
        }
        let dry = Cell {
            floor: self.floor(column),
            level: f32::MIN,
            lake: false,
            flow: Vec2::ZERO,
        };
        self.cells.insert(column, dry);
        Some(dry)
    }

    /// Fills a lake from its deepest point: a priority flood that stops at the
    /// planned level or at the rim where it would spill, whichever is lower.
    /// Water backs up into the channels that enter it.
    fn fill_lake(&mut self, center: Vec2, reach: f32, target: f32) {
        let start = (
            (center.x / self.cell).floor() as i32,
            (center.y / self.cell).floor() as i32,
        );
        let Some(first) = self.cell(start) else {
            return;
        };
        // Heights in millimetres give the heap a total order.
        let key = |height: f32| (f64::from(height) * 1000.0).round() as i64;
        let mut frontier = BinaryHeap::from([Reverse((key(first.floor), start))]);
        let mut seen = HashSet::from([start]);
        // Each column with the highest floor on its way from the start.
        let mut visited = Vec::new();
        let mut level = f32::MIN;
        while let Some(Reverse((_, column))) = frontier.pop() {
            let Some(here) = self.cell(column) else {
                break;
            };
            if here.floor >= target {
                level = target;
                break;
            }
            level = level.max(here.floor);
            // Left the basin: it holds up to the highest point crossed.
            if self.center(column).distance(center) > reach {
                break;
            }
            visited.push((column, level));
            let (x, z) = column;
            for next in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                // The edge of the world holds the water.
                if self.inside(next)
                    && seen.insert(next)
                    && let Some(other) = self.cell(next)
                {
                    frontier.push(Reverse((key(other.floor), next)));
                }
            }
        }
        if frontier.is_empty() {
            level = target;
        }
        // Ground past the rim is only reached through `level`: it stays dry.
        for (column, crossed) in visited {
            if crossed < level
                && let Some(cell) = self.cells.get_mut(&column)
                && cell.floor < level
            {
                cell.level = cell.level.max(level);
                cell.lake = true;
            }
        }
    }

    /// Adds river water up to `level` to a column that no lake holds.
    fn pour(&mut self, column: (i32, i32), level: f32, flow: Vec2) {
        let Some(cell) = self.cell(column) else {
            return;
        };
        // En pendiente, el río que remonta un lago parte de su nivel sin salto.
        if cell.lake && level > cell.level {
            self.cells.insert(
                column,
                Cell {
                    level,
                    flow,
                    ..cell
                },
            );
        } else if !cell.lake {
            // Where two stretches overlap, the lower one holds.
            let level = if cell.level == f32::MIN {
                level
            } else {
                cell.level.min(level)
            };
            self.cells.insert(
                column,
                Cell {
                    level,
                    flow,
                    ..cell
                },
            );
        }
    }

    /// Lowers the river levels until the water is contained. Levels only go
    /// down, so it ends, and the fixed point does not depend on the order.
    fn settle(&mut self) {
        let mut queue: VecDeque<(i32, i32)> = self.cells.keys().copied().collect();
        while let Some(column) = queue.pop_front() {
            let Some(&here) = self.cells.get(&column) else {
                continue;
            };
            if here.lake || !here.wet() {
                continue;
            }
            let (x, z) = column;
            let neighbours = [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)];
            let mut level = here.level;
            for next in neighbours {
                if !self.inside(next) {
                    continue;
                }
                // Dry ground the river never reached must stand above the
                // surface. Next to columns it did reach, wet or dry, the
                // river only falls a small step: lowering one column lowers
                // the ones upstream instead of leaving a jump.
                if let Some(other) = self.cell(next) {
                    if other.level > f32::MIN {
                        level = level.min(other.level + MAX_STEP);
                    } else {
                        level = level.min(other.floor);
                    }
                }
            }
            if level < here.level {
                self.cells.insert(column, Cell { level, ..here });
                queue.push_back(column);
                queue.extend(neighbours);
            }
        }
    }
}

/// Water of the cave pools. Their floor is under the terrain, so it is looked
/// for around the pool level instead of from the surface.
fn pour_pools(grid: &mut Grid<'_>) {
    let field = grid.field;
    for walk in field.plan().caves.iter().map(|c| &c.walk) {
        for pool in &walk.pools {
            let level = pool.center.y - POOL_FREEBOARD;
            let middle = Vec2::new(pool.center.x, pool.center.z);
            let span = |v: f32| {
                let cell = grid.cell;
                ((v - pool.radius) / cell).floor() as i32
                    ..=((v + pool.radius) / cell).floor() as i32
            };
            for x in span(middle.x) {
                for z in span(middle.y) {
                    let p = grid.center((x, z));
                    if p.distance(middle) >= pool.radius {
                        continue;
                    }
                    let solid = |y: f32| field.density_at(p.x, y, p.y) > 0.0;
                    let (mut low, mut high) = (level - POOL_DEPTH - 0.5, level + 0.05);
                    if !solid(low) || solid(high) {
                        continue;
                    }
                    for _ in 0..6 {
                        let mid = (low + high) * 0.5;
                        if solid(mid) {
                            low = mid;
                        } else {
                            high = mid;
                        }
                    }
                    grid.cells.insert(
                        (x, z),
                        Cell {
                            floor: low,
                            level,
                            lake: true,
                            flow: Vec2::ZERO,
                        },
                    );
                }
            }
        }
    }
}

/// Columns of the lakes and rivers of `field`, in plugin coordinates. A pure
/// function of `(seed, config)`, like the terrain.
#[must_use]
pub fn generate_water(field: &DensityField, config: &WorldGenConfig) -> WaterColumns {
    let (width, length) = (config.bounds.width, config.bounds.length);
    let cell = if width.max(length) > FINE_WORLD {
        COARSE_CELL
    } else {
        CELL
    };
    let mut grid = Grid {
        field,
        cell,
        cells: HashMap::new(),
        size: ((width / cell).ceil() as i32, (length / cell).ceil() as i32),
        truncated: false,
    };
    let inside = |p: Vec2| p.x >= 0.0 && p.y >= 0.0 && p.x < width && p.y < length;
    let span = |min: f32, max: f32| (min / cell).floor() as i32..=(max / cell).floor() as i32;

    let plan = field.plan();
    for site in plan.sites.iter().filter(|s| s.kind == FeatureKind::Lake) {
        let Some(lake) = plan.lakes.iter().find(|lake| lake.pos == site.pos) else {
            continue;
        };
        let reach = site.footprint_reach() + LAKE_PAD;
        grid.fill_lake(site.pos, reach, lake.water_level);
    }
    // Desde la versión 2 la superficie es continua y cada columna la toma del
    // tramo más cercano, el mismo que da forma a su cauce.
    let mut reached = Reached::new();
    for river in &plan.rivers {
        let band = river.width * RIVER_BAND;
        for pair in river.points.windows(2) {
            let ((a, ah), (b, bh)) = (pair[0], pair[1]);
            let along = b - a;
            let length_sq = along.length_squared();
            if length_sq < f32::EPSILON {
                continue;
            }
            for x in span(a.x.min(b.x) - band, a.x.max(b.x) + band) {
                for z in span(a.y.min(b.y) - band, a.y.max(b.y) + band) {
                    let p = grid.center((x, z));
                    let t = ((p - a).dot(along) / length_sq).clamp(0.0, 1.0);
                    let away = p.distance(a + along * t);
                    if !inside(p) || away > band {
                        continue;
                    }
                    let bed = ah + (bh - ah) * t;
                    let found = reached.entry((x, z)).or_default();
                    found.push((away, bed, along.normalize()));
                }
            }
        }
    }
    let mut reached: Vec<_> = reached.into_iter().collect();
    reached.sort_unstable_by_key(|(column, _)| *column);
    for (column, found) in reached {
        let beds: Vec<_> = found.iter().map(|f| (f.0, f.1)).collect();
        let nearest = found.iter().min_by(|a, b| a.0.total_cmp(&b.0));
        if let (Some(bed), Some(nearest)) = (blend_bed(&beds), nearest) {
            grid.pour(column, bed - RIVER_FREEBOARD, nearest.2);
        }
    }
    grid.settle();
    pour_pools(&mut grid);

    let mut columns: Vec<_> = grid
        .cells
        .iter()
        .filter(|(_, cell)| cell.wet())
        .map(|(&(x, z), cell)| WgWaterColumn {
            x,
            z,
            floor: cell.floor,
            level: cell.level,
            flow: cell.flow.to_array(),
        })
        .collect();
    columns.sort_unstable_by_key(|c| (c.x, c.z));
    WaterColumns {
        cell_size: cell,
        columns,
        truncated: grid.truncated,
    }
}
