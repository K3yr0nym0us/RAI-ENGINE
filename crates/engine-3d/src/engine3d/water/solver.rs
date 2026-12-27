//! Where a volume of water comes to rest: a priority flood over floor columns.
//!
//! Columns are visited from the lowest reachable floor upwards while the water
//! level still covers them, so walls, basins, spills and drops need no time
//! stepping. Depths are in metres and volumes in "column metres" (m³ / cs²).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use super::constants::MIN_LAKE;
use super::floors::{Column, FloorSource};

const EPS: f32 = 1.0e-3;

/// A column under water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WetColumn {
    pub column: Column,
    pub floor: f32,
    pub level: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Amount {
    /// Free volume (column metres).
    Volume(f32),
    /// Fill a closed basin up to this height.
    UpTo(f32),
}

pub(super) struct Request<'a> {
    /// Columns where water is poured, with their floor.
    pub seeds: &'a [(Column, f32)],
    pub amount: Amount,
    pub cell_size: f32,
    /// Largest horizontal distance (m) from a seed; `None` = unlimited.
    pub reach: Option<f32>,
    pub max_columns: usize,
    /// Thinnest sheet it spreads into (m).
    pub film: f32,
}

#[derive(Debug, Default)]
pub(super) struct Pool {
    pub cells: Vec<WetColumn>,
    /// Walls or rising ground hold all of it.
    pub closed: bool,
    /// The column limit was hit.
    pub capped: bool,
}

/// The floor queries of this tick ran out; ask again on the next one.
#[derive(Debug, PartialEq)]
pub(super) struct Pending;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Edge {
    /// Floor (or height up to which the column is solid), in tenths of mm.
    key: i64,
    column: Column,
    solid: bool,
}

fn key(height: f32) -> i64 {
    (height as f64 * 10_000.0).round() as i64
}

#[derive(Default)]
struct Lake {
    columns: Vec<(Column, f32)>,
    sum: f32,
}

impl Lake {
    fn add(&mut self, column: Column, floor: f32) {
        self.columns.push((column, floor));
        self.sum += floor;
    }

    fn level(&self, volume: f32) -> f32 {
        (volume + self.sum) / self.columns.len().max(1) as f32
    }
}

/// Probe heights in half-cell steps, so that cached floors are reused.
fn snap_up(height: f32, cell_size: f32) -> f32 {
    let step = 0.5 * cell_size;
    (height / step - 1.0e-3).ceil() * step
}

/// Merges back the lakes that the pool has risen to, up to `height`.
fn rejoin(pool: &mut Lake, lakes: &mut Vec<(f32, f32, Lake)>, volume: &mut f32, height: f32) {
    while let Some(&(rim, retained, _)) = lakes.last() {
        if pool.columns.is_empty() || height < rim - EPS || pool.level(*volume) <= rim + EPS {
            break;
        }
        let Some((_, _, lake)) = lakes.pop() else {
            break;
        };
        *volume += retained;
        for (column, floor) in lake.columns {
            pool.add(column, floor);
        }
    }
}

pub(super) fn flood(request: &Request<'_>, floors: &mut dyn FloorSource) -> Result<Pool, Pending> {
    let cs = request.cell_size;
    let mut frontier = BinaryHeap::new();
    let mut seen: HashSet<Column> = HashSet::new();
    for &(column, floor) in request.seeds {
        if seen.insert(column) {
            frontier.push(Reverse(Edge {
                key: key(floor),
                column,
                solid: false,
            }));
        }
    }
    let centers: Vec<(f32, f32)> = request
        .seeds
        .iter()
        .map(|&((x, z), _)| (x as f32, z as f32))
        .collect();
    let within_reach = |column: Column| {
        request.reach.is_none_or(|reach| {
            let reach = reach / cs;
            centers.iter().any(|&(x, z)| {
                let (dx, dz) = (column.0 as f32 - x, column.1 as f32 - z);
                dx * dx + dz * dz <= reach * reach
            })
        })
    };

    let (mut volume, target) = match request.amount {
        Amount::Volume(volume) => (volume, None),
        Amount::UpTo(level) => (0.0, Some(level)),
    };
    let mut pool = Lake::default();
    // Full depressions left behind after spilling over their rim.
    let mut lakes: Vec<(f32, f32, Lake)> = Vec::new();
    let mut previous = f32::MIN;
    let mut pass = f32::MIN;
    let mut closed = true;
    let mut capped = false;

    while let Some(Reverse(edge)) = frontier.pop() {
        let height = edge.key as f32 / 10_000.0;
        // Nothing lower is left and the pool stands above a lake behind it:
        // both are one body again.
        rejoin(&mut pool, &mut lakes, &mut volume, height);
        let level = target.unwrap_or_else(|| pool.level(volume));
        let covered = pool.columns.is_empty() || height < level - request.film;
        if edge.solid {
            if covered {
                // Water got above what is known of this column: look higher.
                let probe = snap_up(level.min(height + 4.0 * cs) + cs, cs);
                let floor = floors.floor(edge.column, probe).ok_or(Pending)?;
                let solid = floor >= probe - EPS;
                frontier.push(Reverse(Edge {
                    key: key(if solid { probe } else { floor }),
                    column: edge.column,
                    solid,
                }));
                continue;
            }
            closed &= height >= level - EPS;
            break;
        }
        if !covered {
            closed &= height >= level - EPS;
            break;
        }
        if pool.columns.len() + lakes.iter().map(|l| l.2.columns.len()).sum::<usize>()
            >= request.max_columns
        {
            capped = true;
            closed = false;
            break;
        }

        // Going down right after the highest point so far: a rim was crossed.
        if target.is_none() && height < previous - EPS && previous >= pass - EPS {
            let retained: f32 = pool.columns.iter().map(|&(_, f)| (pass - f).max(0.0)).sum();
            if retained > MIN_LAKE / (cs * cs) && volume > retained {
                volume -= retained;
                lakes.push((pass, retained, std::mem::take(&mut pool)));
            }
        }
        previous = height;
        pass = pass.max(height);
        pool.add(edge.column, height);

        let level = target.unwrap_or_else(|| pool.level(volume));
        let (x, z) = edge.column;
        for column in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
            if seen.contains(&column) {
                continue;
            }
            let probe = snap_up(level.min(height + 1.5 * cs).max(height + 0.5 * cs), cs);
            if !within_reach(column) {
                // Still looked at: the shoreline must tell a wall from open ground.
                floors.floor(column, probe).ok_or(Pending)?;
                seen.insert(column);
                closed = false;
                continue;
            }
            let floor = floors.floor(column, probe).ok_or(Pending)?;
            seen.insert(column);
            let solid = floor >= probe - EPS;
            frontier.push(Reverse(Edge {
                key: key(if solid { probe } else { floor }),
                column,
                solid,
            }));
        }
    }

    rejoin(&mut pool, &mut lakes, &mut volume, f32::MAX);
    let mut cells = Vec::new();
    let level = target.unwrap_or_else(|| {
        // Columns above the final level are dry: solve again without them.
        let mut sorted: Vec<f32> = pool.columns.iter().map(|&(_, f)| f).collect();
        sorted.sort_by(f32::total_cmp);
        let mut sum = 0.0;
        let mut level = f32::MIN;
        for (i, &floor) in sorted.iter().enumerate() {
            sum += floor;
            level = (volume + sum) / (i + 1) as f32;
            if sorted.get(i + 1).is_none_or(|&next| level <= next) {
                break;
            }
        }
        level
    });
    let mut push = |columns: &[(Column, f32)], level: f32| {
        cells.extend(
            columns
                .iter()
                .filter(|&&(_, floor)| floor < level - EPS)
                .map(|&(column, floor)| WetColumn {
                    column,
                    floor,
                    level,
                }),
        );
    };
    push(&pool.columns, level);
    for (rim, _, lake) in &lakes {
        push(&lake.columns, *rim);
    }
    cells.sort_by_key(|cell| cell.column);
    Ok(Pool {
        cells,
        closed,
        capped,
    })
}
