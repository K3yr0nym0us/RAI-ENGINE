//! Scheduling of the water: when to query floors, simulate and re-mesh.
//!
//! Water that stops changing falls asleep and only compares the static
//! geometry at tick rate. Floors are stored per column (XZ) so this stays
//! valid for a column-based water representation.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::ipc::SaveParticleEmitterSnapshot;

use super::constants::{
    DEFAULT_CELL_SIZE, DEFAULT_COHESION, DEFAULT_LIQUID_COLOR, DEFAULT_VISCOSITY, LIQUID_WIRE,
    TICK_INTERVAL,
};
use super::system::WaterSystem;

/// Velocity change per tick under which the flow counts as still.
const STILL_VELOCITY: f32 = 1.0e-3;
/// Ticks awake after which inertia is dropped and levels swapping inside the
/// same cells count as rest: the automaton can jitter forever in a basin.
const CALM_AFTER: u32 = 50;
/// Cells a buried source may climb to get out of the ground.
const MAX_LIFT: u32 = 16;

impl WaterSystem {
    /// `true` while nothing is being simulated.
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// Frame update. Returns the interpolation alpha when the mesh has to be
    /// rebuilt and uploaded, `None` when the current one is still valid.
    pub(super) fn advance(&mut self, physics: &PhysicsWorld, dt: f32, camera: Vec3) -> Option<f32> {
        if self.is_empty() {
            return None;
        }
        self.tick_accum += dt.min(0.05);
        if self.tick_accum < TICK_INTERVAL {
            // Between ticks only a pending transition needs new frames.
            return (!self.asleep && self.is_animating()).then(|| self.tick_accum / TICK_INTERVAL);
        }
        self.tick_accum -= TICK_INTERVAL;
        if self.run_step(physics) {
            return Some(0.0);
        }
        // A resting pool is only re-meshed when the camera changes its LOD.
        let synced = self.stats.mesh_lod_step;
        (synced != 0 && synced != self.lod_step_for_camera(camera)).then_some(1.0)
    }

    /// Wakes on relevant changes and simulates one tick if awake. Returns
    /// whether the mesh is stale.
    pub(super) fn run_step(&mut self, physics: &PhysicsWorld) -> bool {
        let woken = self.sync_solids(physics);
        if self.asleep && !self.dirty && !woken {
            return false;
        }
        let mut floors_changed = self.refresh_floors(physics);
        let was_animating = self.is_animating();
        let edited = std::mem::replace(&mut self.dirty, false);
        let reservoir = self.reservoir.clone();
        self.awake_ticks = if woken || edited {
            0
        } else {
            self.awake_ticks.saturating_add(1)
        };
        if self.awake_ticks > CALM_AFTER {
            self.velocity.clear();
        }
        let velocity = self.velocity.clone();

        let occupied: HashSet<_> = self.cells.keys().copied().collect();
        let floors = std::mem::take(&mut self.floor_cache);
        self.step(&floors);
        self.floor_cache = floors;

        let cells_changed = std::mem::replace(&mut self.dirty, false);
        floors_changed |= self.refresh_floors(physics);
        self.prune_floor_cache();
        let jitter = self.awake_ticks > CALM_AFTER
            && occupied.len() == self.cells.len()
            && occupied.iter().all(|cell| self.cells.contains_key(cell));
        self.asleep = !floors_changed
            && reservoir == self.reservoir
            && (jitter || !cells_changed && velocity_is_still(&velocity, &self.velocity));
        edited || cells_changed || floors_changed || was_animating
    }

    /// Compares the static geometry with the last one seen and forgets the
    /// floors under whatever was added, moved or removed.
    fn sync_solids(&mut self, physics: &PhysicsWorld) -> bool {
        let solids = physics.static_solids();
        if solids == self.solids {
            return false;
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
        let cs = self.cell_size();
        let before = self.floor_refs.len();
        self.floor_refs.retain(|&(ix, iz), &mut top| {
            let x = (ix as f32 + 0.5) * cs;
            let z = (iz as f32 + 0.5) * cs;
            !changed.iter().any(|stamp| {
                x >= stamp.min.x
                    && x <= stamp.max.x
                    && z >= stamp.min.z
                    && z <= stamp.max.z
                    && (stamp.terrain || stamp.min.y <= top + cs)
            })
        });
        self.solids = solids;
        self.floor_refs.len() != before
    }

    /// Queries the floor of the columns that need it. The ray starts at the
    /// water level of the column, so roofs and bridges above it are ignored.
    fn refresh_floors(&mut self, physics: &PhysicsWorld) -> bool {
        let cs = self.cell_size();
        let mut wet: HashMap<(i32, i32), f32> = HashMap::new();
        let tops = self
            .cells
            .keys()
            .copied()
            .chain(self.sources.iter().map(|source| source.cell));
        for (ix, iy, iz) in tops {
            let top = (iy + 1) as f32 * cs;
            let entry = wet.entry((ix, iz)).or_insert(top);
            *entry = entry.max(top);
        }

        let mut changed = false;
        for &(ix, iz) in &self.query_cache {
            let mut top = wet.get(&(ix, iz)).copied().unwrap_or_else(|| {
                (-2..=2)
                    .flat_map(|dx| (-2..=2).map(move |dz| (ix + dx, iz + dz)))
                    .filter_map(|column| wet.get(&column).copied())
                    .fold(f32::MIN, f32::max)
            });
            if top == f32::MIN {
                continue;
            }
            let cached = self.floor_cache.get(&(ix, iz)).copied();
            if let (Some(floor), Some(&seen)) = (cached, self.floor_refs.get(&(ix, iz)))
                && top <= seen + 1.0e-4
                && (top >= seen - 1.0e-4 || floor < top - 1.0e-3)
            {
                continue;
            }
            let x = (ix as f32 + 0.5) * cs;
            let z = (iz as f32 + 0.5) * cs;
            let query = |top: f32| {
                physics
                    .static_floor_below(&self.solids, x, top, z)
                    // Nothing below: the implicit ground at y = 0, or hold the
                    // water where it is when it is already under it.
                    .unwrap_or(if top > 1.0e-3 { 0.0 } else { top - cs })
            };
            let mut floor = query(top);
            if self
                .sources
                .iter()
                .any(|source| (source.cell.0, source.cell.2) == (ix, iz))
            {
                for _ in 0..MAX_LIFT {
                    if floor < top - 1.0e-3 {
                        break;
                    }
                    top += cs;
                    floor = query(top);
                }
            }
            changed |= cached != Some(floor);
            self.floor_cache.insert((ix, iz), floor);
            self.floor_refs.insert((ix, iz), top);
        }
        changed
    }

    /// Replaces the sources with the liquid cubes of a saved scene.
    pub(crate) fn restore(&mut self, emitters: &[SaveParticleEmitterSnapshot]) {
        self.clear();
        for saved in emitters.iter().filter(|s| s.material == LIQUID_WIRE) {
            // Saves without `color` predate the liquid properties.
            let cohesion = if saved.color.is_some() {
                saved.cohesion
            } else {
                DEFAULT_COHESION
            };
            self.add_liquid_source(
                saved.id,
                saved.position,
                saved.cell_size.unwrap_or(DEFAULT_CELL_SIZE),
                saved.color.unwrap_or(DEFAULT_LIQUID_COLOR),
                saved.viscosity.unwrap_or(DEFAULT_VISCOSITY),
                cohesion,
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
                cell_size: Some(source.cell_size),
                color: Some(source.color),
                viscosity: Some(source.viscosity),
                cohesion: source.cohesion,
                soft: true,
                ..Default::default()
            });
        }
    }
}

fn velocity_is_still(
    before: &HashMap<super::model::Cell, [f32; 2]>,
    after: &HashMap<super::model::Cell, [f32; 2]>,
) -> bool {
    after.iter().all(|(cell, v)| {
        let old = before.get(cell).copied().unwrap_or([0.0; 2]);
        (v[0] - old[0]).abs() <= STILL_VELOCITY && (v[1] - old[1]).abs() <= STILL_VELOCITY
    })
}
