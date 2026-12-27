//! Floor height of each XZ column, queried from the static geometry on demand.

use std::collections::HashMap;

use crate::engine3d::config_3d::physics_3d::{PhysicsWorld, StaticSolids};

pub type Column = (i32, i32);

pub(super) trait FloorSource {
    /// Highest solid surface at or below `probe`; `probe` itself when that
    /// height is inside a solid. `None` when the query budget ran out.
    fn floor(&mut self, column: Column, probe: f32) -> Option<f32>;
}

/// Cached answers: `(floor, probe)` pairs per column.
#[derive(Default)]
pub(super) struct FloorCache(HashMap<Column, Vec<(f32, f32)>>);

impl FloorCache {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Forgets the columns accepted by `stale`; returns them.
    pub fn invalidate(&mut self, mut stale: impl FnMut(Column, f32) -> bool) -> Vec<Column> {
        let mut gone = Vec::new();
        self.0.retain(|&column, answers| {
            let top = answers.iter().fold(f32::MIN, |top, a| top.max(a.1));
            let drop = stale(column, top);
            if drop {
                gone.push(column);
            }
            !drop
        });
        gone
    }

    /// `None`: never asked. `Some(None)`: solid wherever it was looked at.
    pub fn column(&self, column: Column) -> Option<Option<f32>> {
        self.0.contains_key(&column).then(|| self.known(column))
    }

    /// Lowest real floor known for the column.
    pub fn known(&self, column: Column) -> Option<f32> {
        self.0
            .get(&column)?
            .iter()
            .filter(|(floor, probe)| *floor < probe - 1.0e-3)
            .map(|a| a.0)
            .reduce(f32::min)
    }
}

pub(super) struct PhysicsFloors<'a> {
    pub cache: &'a mut FloorCache,
    pub physics: &'a PhysicsWorld,
    pub solids: &'a StaticSolids,
    pub cell_size: f32,
    /// Where water poured over nothing below height zero stays.
    pub void_floor: f32,
    pub budget: &'a mut usize,
}

impl FloorSource for PhysicsFloors<'_> {
    fn floor(&mut self, column: Column, probe: f32) -> Option<f32> {
        let answers = self.cache.0.entry(column).or_default();
        if let Some(&(floor, _)) = answers.iter().find(|&&(floor, asked)| {
            (probe - asked).abs() < 1.0e-3
                || (floor < asked - 1.0e-3 && probe <= asked && probe > floor)
        }) {
            return Some(floor.min(probe));
        }
        *self.budget = self.budget.checked_sub(1)?;
        let x = (column.0 as f32 + 0.5) * self.cell_size;
        let z = (column.1 as f32 + 0.5) * self.cell_size;
        let floor = self
            .physics
            .static_floor_below(self.solids, x, probe, z)
            // Nothing below: the implicit ground at y = 0, or, already under
            // it, hold the water one cell below the probe.
            .unwrap_or(if probe > 1.0e-3 {
                0.0
            } else if self.void_floor < probe - 1.0e-3 {
                self.void_floor
            } else {
                probe - self.cell_size
            });
        answers.push((floor, probe));
        Some(floor)
    }
}
