//! Scheduling: which bodies of water to compute, merge or leave sleeping.

use std::collections::HashMap;

use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::ipc::SaveParticleEmitterSnapshot;

use super::constants::{
    CONTAINED_FILM, DEFAULT_CELL_SIZE, DEFAULT_COHESION, DEFAULT_LIQUID_COLOR, DEFAULT_VISCOSITY,
    FILM, FLOOR_QUERIES_PER_TICK, FLOW_MESH_INTERVAL, FLOW_SECONDS, LIQUID_WIRE, MAX_AWAKE_BODIES,
    MAX_BODY_COLUMNS, MAX_TOTAL_COLUMNS, REACH_PER_CUBE, TICK_INTERVAL,
};
use super::floors::{Column, FloorSource, PhysicsFloors};
use super::model::{Body, WaterLimit, WaterSource};
use super::shore::Reach;
use super::solver::{Amount, Pending, Pool, Request, flood};
use super::system::WaterSystem;

/// Cells a buried source may climb to get out of the ground.
const MAX_LIFT: u32 = 16;

impl WaterSystem {
    /// Frame update. Returns `true` when the mesh has to be rebuilt.
    pub(super) fn advance(&mut self, physics: &PhysicsWorld, dt: f32) -> bool {
        let dt = dt.min(0.05);
        self.tick_accum += dt;
        if self.tick_accum >= TICK_INTERVAL {
            self.tick_accum -= TICK_INTERVAL;
            if !self.is_empty() && self.run_step(physics) {
                return true;
            }
        }
        if self.flow >= 1.0 {
            return false;
        }
        self.flow = (self.flow + dt / FLOW_SECONDS).min(1.0);
        self.flow_mesh_accum += dt;
        if self.flow < 1.0 && self.flow_mesh_accum < FLOW_MESH_INTERVAL {
            return false;
        }
        self.flow_mesh_accum = 0.0;
        true
    }

    /// Wakes the bodies touched by changes and computes the pending ones.
    /// Returns whether the mesh is stale.
    pub(super) fn run_step(&mut self, physics: &PhysicsWorld) -> bool {
        self.sync_solids(physics);
        let mut budget = FLOOR_QUERIES_PER_TICK;
        let mut changed = false;
        for _ in 0..MAX_AWAKE_BODIES {
            let Some(index) = self.bodies.iter().position(|body| body.dirty) else {
                break;
            };
            match self.solve(index, physics, &mut budget) {
                Ok(moved) => changed |= moved,
                Err(Pending) => break,
            }
        }
        if changed {
            self.refresh_surface();
            self.flow = 0.0;
        }
        let stale = changed || self.dirty;
        self.dirty = false;
        stale
    }

    /// Forgets where the water rests and computes it again from the sources.
    /// Bodies never split on their own, so water solved while the scene was
    /// still incomplete must not be kept.
    pub(super) fn resettle(&mut self) {
        self.bodies = self
            .sources
            .iter()
            .map(|source| Body {
                sources: vec![source.id],
                dirty: true,
                ..Body::default()
            })
            .collect();
        self.floors.clear();
        self.refresh_surface();
        self.dirty = true;
    }

    /// Compares the static geometry with the last one seen, forgets the floors
    /// under whatever changed and wakes the water next to it.
    fn sync_solids(&mut self, physics: &PhysicsWorld) {
        let solids = physics.static_solids();
        if solids == self.solids {
            return;
        }
        let changed: Vec<_> = self
            .solids
            .iter()
            .filter(|&(handle, stamp)| solids.get(handle) != Some(stamp))
            .chain(
                solids
                    .iter()
                    .filter(|&(handle, stamp)| self.solids.get(handle) != Some(stamp)),
            )
            .map(|(_, stamp)| *stamp)
            .collect();
        self.solids = solids;
        let cs = self.cell_size();
        let gone = self.floors.invalidate(|(ix, iz), top| {
            let x = (ix as f32 + 0.5) * cs;
            let z = (iz as f32 + 0.5) * cs;
            changed.iter().any(|stamp| {
                x >= stamp.min.x
                    && x <= stamp.max.x
                    && z >= stamp.min.z
                    && z <= stamp.max.z
                    && (stamp.terrain || stamp.min.y <= top + cs)
            })
        });
        for body in &mut self.bodies {
            body.dirty |= body.bounds.is_some_and(|(min, max)| {
                gone.iter()
                    .any(|c| c.0 >= min.0 && c.0 <= max.0 && c.1 >= min.1 && c.1 <= max.1)
            });
        }
    }

    /// Floor under each source of a body, climbing out of solids.
    fn seeds(
        &self,
        ids: &[u64],
        floors: &mut PhysicsFloors<'_>,
    ) -> Result<Vec<(Column, f32, WaterSource)>, Pending> {
        let cs = floors.cell_size;
        let mut seeds = Vec::new();
        for source in self.sources.iter().filter(|s| ids.contains(&s.id)) {
            let column = source.column(cs);
            let mut probe = ((source.position[1] / cs).floor() + 1.0) * cs;
            let mut floor = floors.floor(column, probe).ok_or(Pending)?;
            for _ in 0..MAX_LIFT {
                if floor < probe - 1.0e-3 {
                    break;
                }
                probe += cs;
                floor = floors.floor(column, probe).ok_or(Pending)?;
            }
            seeds.push((column, floor, source.clone()));
        }
        Ok(seeds)
    }

    /// Where the water of these sources rests.
    fn pour(
        &mut self,
        ids: &[u64],
        physics: &PhysicsWorld,
        budget: &mut usize,
    ) -> Result<(Pool, bool, Option<f32>), Pending> {
        let cs = self.cell_size();
        let cube = self.cube_volume();
        let solids = std::mem::take(&mut self.solids);
        let mut cache = std::mem::take(&mut self.floors);
        let mut floors = PhysicsFloors {
            cache: &mut cache,
            physics,
            solids: &solids,
            cell_size: cs,
            void_floor: self
                .sources
                .iter()
                .filter(|s| ids.contains(&s.id))
                .map(|s| (s.position[1] / cs).floor() * cs)
                .fold(f32::MAX, f32::min),
            budget,
        };
        let result = self.seeds(ids, &mut floors).and_then(|seeds| {
            let area = cs * cs;
            let mut volume = 0.0;
            let mut basin_open = false;
            for (column, floor, source) in &seeds {
                let filled = match source.fill_level {
                    Some(level) if level > *floor => {
                        let pool = flood(
                            &Request {
                                seeds: &[(*column, *floor)],
                                amount: Amount::UpTo(level),
                                cell_size: cs,
                                reach: None,
                                max_columns: MAX_BODY_COLUMNS,
                                film: CONTAINED_FILM,
                            },
                            &mut floors,
                        )?;
                        basin_open |= !pool.closed;
                        pool.closed.then(|| {
                            pool.cells
                                .iter()
                                .map(|c| (c.level - c.floor) * area)
                                .sum::<f32>()
                        })
                    }
                    _ => None,
                };
                volume += filled.unwrap_or(source.amount * cube);
            }
            let columns: Vec<_> = seeds.iter().map(|s| (s.0, s.1)).collect();
            let mut request = Request {
                seeds: &columns,
                amount: Amount::Volume(volume / area),
                cell_size: cs,
                reach: None,
                max_columns: MAX_BODY_COLUMNS,
                film: CONTAINED_FILM,
            };
            let mut pool = flood(&request, &mut floors)?;
            // Open ground: each cube of water adds its reach.
            if !pool.closed {
                request.reach = Some(REACH_PER_CUBE * cs * (volume / cube).max(1.0));
                request.film = FILM;
                pool = flood(&request, &mut floors)?;
            }
            Ok((pool, basin_open, request.reach))
        });
        self.floors = cache;
        self.solids = solids;
        result
    }

    /// Computes a body, absorbing every other body its water touches.
    fn solve(
        &mut self,
        index: usize,
        physics: &PhysicsWorld,
        budget: &mut usize,
    ) -> Result<bool, Pending> {
        let mut ids = self.bodies[index].sources.clone();
        let cs = self.cell_size();
        let (pool, basin_open, reach, absorbed) = loop {
            let (pool, basin_open, reach) = self.pour(&ids, physics, budget)?;
            let wet: std::collections::HashSet<Column> =
                pool.cells.iter().map(|c| c.column).collect();
            let touched: Vec<usize> = self
                .bodies
                .iter()
                .enumerate()
                .filter(|&(other, body)| {
                    other != index
                        && !body.sources.iter().any(|id| ids.contains(id))
                        && (body.cells.iter().any(|c| wet.contains(&c.column))
                            || self.sources.iter().any(|s| {
                                body.sources.contains(&s.id) && wet.contains(&s.column(cs))
                            }))
                })
                .map(|(other, _)| other)
                .collect();
            if touched.is_empty() {
                let absorbed: Vec<usize> = self
                    .bodies
                    .iter()
                    .enumerate()
                    .filter(|&(other, body)| {
                        other != index && body.sources.iter().any(|id| ids.contains(id))
                    })
                    .map(|(other, _)| other)
                    .collect();
                break (pool, basin_open, reach, absorbed);
            }
            for other in touched {
                ids.extend(self.bodies[other].sources.iter().copied());
            }
        };
        ids.sort_unstable();
        ids.dedup();

        let others: usize = self
            .bodies
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index && !absorbed.contains(i))
            .map(|(_, body)| body.cells.len())
            .sum();
        let mut cells = pool.cells;
        if pool.capped {
            self.report(WaterLimit::Area);
        }
        if cells.len() + others > MAX_TOTAL_COLUMNS {
            cells.truncate(MAX_TOTAL_COLUMNS.saturating_sub(others));
            self.report(WaterLimit::Area);
        }
        if basin_open {
            self.report(WaterLimit::BasinOpen);
        }

        // The columns around the water and its sources are the relevant ones.
        let bounds = cells
            .iter()
            .map(|c| c.column)
            .chain(
                self.sources
                    .iter()
                    .filter(|s| ids.contains(&s.id))
                    .map(|s| s.column(cs)),
            )
            .fold(None, |bounds: Option<(Column, Column)>, c| {
                let (min, max) = bounds.unwrap_or((c, c));
                Some((
                    (min.0.min(c.0), min.1.min(c.1)),
                    (max.0.max(c.0), max.1.max(c.1)),
                ))
            })
            .map(|(min, max)| ((min.0 - 1, min.1 - 1), (max.0 + 1, max.1 + 1)));

        let mut previous: HashMap<Column, _> = HashMap::new();
        let mut previous_reaches = Vec::new();
        for &other in absorbed.iter().chain([&index]) {
            previous_reaches.extend(self.bodies[other].reach.clone());
            previous.extend(self.bodies[other].cells.iter().map(|c| (c.column, *c)));
        }
        let moved = previous.len() != cells.len()
            || cells.iter().any(|c| previous.get(&c.column) != Some(c));
        let reach = reach.map(|reach| Reach {
            centers: self
                .sources
                .iter()
                .filter(|s| ids.contains(&s.id))
                .map(|s| s.column(cs))
                .collect(),
            limit: reach / cs,
        });
        let body = &mut self.bodies[index];
        body.reach = reach;
        body.previous_reaches = previous_reaches;
        body.sources = ids;
        body.previous = previous.into_values().collect();
        body.previous.sort_by_key(|c| c.column);
        body.cells = cells;
        body.bounds = bounds;
        body.dirty = false;
        self.stats.solves += 1;
        let mut position = 0;
        self.bodies.retain(|_| {
            position += 1;
            !absorbed.contains(&(position - 1))
        });
        Ok(moved)
    }

    /// Replaces the sources with the liquid cubes of a saved scene.
    pub(crate) fn restore(&mut self, emitters: &[SaveParticleEmitterSnapshot]) {
        self.clear();
        for saved in emitters.iter().filter(|s| s.material == LIQUID_WIRE) {
            // Saves without `color` predate the liquid properties.
            self.cohesion = if saved.color.is_some() {
                saved.cohesion
            } else {
                DEFAULT_COHESION
            };
            self.add_liquid_source(
                WaterSource {
                    id: saved.id,
                    position: saved.position,
                    amount: saved.amount.unwrap_or(1.0),
                    fill_level: saved.fill_level,
                },
                saved.cell_size.unwrap_or(DEFAULT_CELL_SIZE),
                saved.color.unwrap_or(DEFAULT_LIQUID_COLOR),
                saved.viscosity.unwrap_or(DEFAULT_VISCOSITY),
            );
        }
    }

    /// Liquid cubes in the snapshot format shared with the particle emitters.
    pub(crate) fn export_into(&self, emitters: &mut Vec<SaveParticleEmitterSnapshot>) {
        for source in &self.sources {
            emitters.push(SaveParticleEmitterSnapshot {
                id: source.id,
                material: LIQUID_WIRE.to_string(),
                position: source.position,
                amount: Some(source.amount),
                fill_level: source.fill_level,
                cell_size: Some(self.cell_size()),
                color: Some(self.color),
                viscosity: Some(self.viscosity),
                cohesion: self.cohesion,
                enabled: true,
                soft: true,
                ..Default::default()
            });
        }
    }

    pub(crate) fn set_cohesion(&mut self, cohesion: f32) {
        self.cohesion = cohesion.clamp(0.0, 1.0);
    }
}
