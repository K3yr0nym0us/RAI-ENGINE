use std::collections::HashMap;

use crate::engine3d::config_3d::physics_3d::StaticSolids;

use super::constants::{
    CUBE_CELLS, DEFAULT_CELL_SIZE, DEFAULT_LIQUID_COLOR, DEFAULT_VISCOSITY, FAR_DISTANCE,
    FAR_MARGIN, MAX_CELL, MAX_CUBES_PER_SOURCE, MAX_SOURCES, MAX_TOTAL_CUBES, MIN_CELL,
};
use super::floors::{Column, FloorCache};
use super::model::{Body, WaterLimit, WaterSource, WaterStats};
use super::solver::WetColumn;

#[derive(Default)]
pub struct WaterSystem {
    pub(super) sources: Vec<WaterSource>,
    pub(super) bodies: Vec<Body>,
    /// Water under each wet column, for gameplay queries.
    pub(super) surface: HashMap<Column, WetColumn>,
    pub(super) cell_size: f32,
    /// Liquid properties shared by all the water (one mesh, one color).
    pub(super) color: [f32; 3],
    pub(super) viscosity: f32,
    pub(super) cohesion: f32,
    pub(super) floors: FloorCache,
    /// Static geometry seen on the last tick.
    pub(super) solids: StaticSolids,
    pub(super) stats: WaterStats,
    /// Seconds of engine time, for the animated ripples.
    pub(super) clock: f32,
    pub(super) tick_accum: f32,
    /// Progress of the current transition, `1.0` when at rest.
    pub(super) flow: f32,
    pub(super) flow_mesh_accum: f32,
    /// Camera far away: coarser shoreline.
    pub(super) far: bool,
    /// The mesh no longer matches the bodies.
    pub(super) dirty: bool,
    pub(super) limits: Vec<WaterLimit>,
    pub(super) entity: Option<crate::engine3d::ecs::EntityId>,
    pub(super) mesh_idx: Option<usize>,
    /// Lakes, rivers and seas: level defined, never simulated.
    pub mass: super::mass::MassWaters,
    pub(super) ramp_tex: Option<([f32; 3], usize)>,
}

impl WaterSystem {
    pub fn cell_size(&self) -> f32 {
        if self.cell_size > 0.0 {
            self.cell_size
        } else {
            DEFAULT_CELL_SIZE
        }
    }

    /// Volume of one cube of water (m³).
    pub fn cube_volume(&self) -> f32 {
        CUBE_CELLS * self.cell_size().powi(3)
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn sources(&self) -> &[WaterSource] {
        &self.sources
    }

    /// Id for a source added without one: above every default id in use, so it
    /// never replaces a saved source.
    pub fn next_source_id(&self) -> u64 {
        const BASE: u64 = 0x7000_0000_0000_0000;
        self.sources
            .iter()
            .filter(|source| source.id >= BASE)
            .map(|source| source.id.saturating_add(1))
            .fold(BASE, u64::max)
    }

    pub fn clock(&self) -> f32 {
        self.clock
    }

    /// Surface entities of both kinds of water.
    pub fn is_surface(&self, entity: crate::engine3d::ecs::EntityId) -> bool {
        self.entity == Some(entity) || self.mass.is_surface(entity)
    }

    pub fn color(&self) -> [f32; 3] {
        self.color
    }

    pub fn entity(&self) -> Option<crate::engine3d::ecs::EntityId> {
        self.entity
    }

    /// Wet columns.
    pub fn cell_count(&self) -> usize {
        self.surface.len()
    }

    pub fn stats(&self) -> WaterStats {
        self.stats
    }

    /// Water stored in the wet columns (m³).
    pub fn volume(&self) -> f32 {
        let area = self.cell_size() * self.cell_size();
        // Summed in column order so that equal scenes give equal results.
        self.bodies
            .iter()
            .flat_map(|body| &body.cells)
            .map(|c| (c.level - c.floor) * area)
            .sum()
    }

    pub fn body_count(&self) -> usize {
        self.bodies.len()
    }

    /// Surface and floor height of the water at a world XZ position.
    pub fn surface_at(&self, x: f32, z: f32) -> Option<(f32, f32)> {
        let cs = self.cell_size();
        let column = ((x / cs).floor() as i32, (z / cs).floor() as i32);
        self.surface
            .get(&column)
            .map(|c| (c.level, c.floor))
            .or_else(|| self.mass.surface_at(x, z).map(|s| (s.0, s.1)))
    }

    /// Color of the water at a world XZ position.
    pub fn color_at(&self, x: f32, z: f32) -> [f32; 3] {
        let cs = self.cell_size();
        let column = ((x / cs).floor() as i32, (z / cs).floor() as i32);
        match self.mass.surface_at(x, z) {
            Some(mass) if !self.surface.contains_key(&column) => mass.2,
            _ => self.color,
        }
    }

    /// How deep a point is under the surface (`None` = not in water).
    pub fn depth_at(&self, point: glam::Vec3) -> Option<f32> {
        let (level, floor) = self.surface_at(point.x, point.z)?;
        (point.y <= level && point.y >= floor - 0.5).then_some(level - point.y)
    }

    /// Distance LOD of the shoreline, with hysteresis. `true` = mesh again.
    pub(super) fn update_detail(&mut self, eye: glam::Vec3) -> bool {
        let cs = self.cell_size();
        let distance = self
            .bodies
            .iter()
            .filter_map(|body| body.bounds)
            .map(|(min, max)| {
                let gap = |p: f32, a: i32, b: i32| {
                    (a as f32 * cs - p).max(p - (b + 1) as f32 * cs).max(0.0)
                };
                gap(eye.x, min.0, max.0).hypot(gap(eye.z, min.1, max.1))
            })
            .fold(f32::MAX, f32::min);
        if distance == f32::MAX {
            return false;
        }
        let threshold = if self.far {
            FAR_DISTANCE - FAR_MARGIN
        } else {
            FAR_DISTANCE + FAR_MARGIN
        };
        let far = distance.hypot(eye.y) > threshold;
        std::mem::replace(&mut self.far, far) != far
    }

    /// Water at rest: nothing to compute or draw again.
    pub fn is_asleep(&self) -> bool {
        self.flow >= 1.0 && !self.dirty && self.bodies.iter().all(|body| !body.dirty)
    }

    /// Fuentes pickables por el viewport: comparte el cableado de hover y click
    /// derecho de los emisores.
    pub fn pickable(&self) -> Vec<(u64, [f32; 3])> {
        self.sources
            .iter()
            .map(|source| (source.id, source.position))
            .chain(self.mass.elements().iter().map(|w| (w.id, w.position)))
            .collect()
    }

    /// Messages of the limits reached since the last call.
    pub fn take_limits(&mut self) -> Vec<WaterLimit> {
        std::mem::take(&mut self.limits)
    }

    pub(super) fn report(&mut self, limit: WaterLimit) {
        if !self.limits.contains(&limit) {
            self.limits.push(limit);
        }
    }

    /// Adds one cube of default water.
    pub fn add_source(&mut self, id: u64, position: [f32; 3], cell_size: f32) {
        self.add_liquid_source(
            WaterSource {
                id,
                position,
                amount: 1.0,
                fill_level: None,
            },
            cell_size,
            DEFAULT_LIQUID_COLOR,
            DEFAULT_VISCOSITY,
        );
    }

    /// Adds or replaces a source. Every source shares the cell size and color
    /// of the latest one. Returns `false` when a limit rejects it.
    pub fn add_liquid_source(
        &mut self,
        mut source: WaterSource,
        cell_size: f32,
        color: [f32; 3],
        viscosity: f32,
    ) -> bool {
        if !source.position.iter().all(|v| v.is_finite()) {
            return false;
        }
        source.fill_level = source.fill_level.filter(|v| v.is_finite());
        let existing = self.sources.iter().position(|s| s.id == source.id);
        if existing.is_none() && self.sources.len() >= MAX_SOURCES {
            self.report(WaterLimit::Sources);
            return false;
        }
        let used: f32 = self
            .sources
            .iter()
            .filter(|s| s.id != source.id)
            .map(|s| s.amount)
            .sum();
        let free = MAX_TOTAL_CUBES - used;
        let wanted = if source.amount.is_finite() {
            source.amount.max(0.1)
        } else {
            1.0
        };
        source.amount = wanted.min(MAX_CUBES_PER_SOURCE).min(free);
        if source.amount < wanted {
            self.report(WaterLimit::Volume);
        }
        if source.amount < 0.1 {
            return false;
        }

        let cell_size = cell_size.clamp(MIN_CELL, MAX_CELL);
        if self.cell_size != cell_size {
            self.cell_size = cell_size;
            self.floors.clear();
            self.bodies.iter_mut().for_each(|body| body.dirty = true);
        }
        self.color = color.map(|c| c.clamp(0.0, 1.0));
        self.viscosity = viscosity.clamp(0.0, 1.0);

        match existing {
            Some(index) => {
                self.split_bodies_of(source.id);
                self.sources[index] = source.clone();
            }
            None => self.sources.push(source.clone()),
        }
        self.bodies.push(Body {
            sources: vec![source.id],
            dirty: true,
            ..Body::default()
        });
        self.dirty = true;
        true
    }

    /// Dissolves the body holding `id`; its other sources are computed again.
    fn split_bodies_of(&mut self, id: u64) {
        let Some(index) = self.bodies.iter().position(|b| b.sources.contains(&id)) else {
            return;
        };
        let body = self.bodies.remove(index);
        self.bodies.extend(
            body.sources
                .into_iter()
                .filter(|&other| other != id)
                .map(|other| Body {
                    sources: vec![other],
                    dirty: true,
                    ..Body::default()
                }),
        );
        self.refresh_surface();
    }

    pub fn remove_source(&mut self, id: u64) {
        if !self.sources.iter().any(|s| s.id == id) {
            return;
        }
        self.split_bodies_of(id);
        self.sources.retain(|source| source.id != id);
        self.dirty = true;
    }

    pub fn clear(&mut self) {
        self.sources.clear();
        self.bodies.clear();
        self.surface.clear();
        self.floors.clear();
        self.limits.clear();
        self.flow = 1.0;
        self.dirty = true;
    }

    pub(super) fn refresh_surface(&mut self) {
        self.surface.clear();
        for cell in self.bodies.iter().flat_map(|body| &body.cells) {
            self.surface.insert(cell.column, *cell);
        }
        self.stats.cells = self.surface.len();
        self.stats.bodies = self.bodies.len();
    }
}
