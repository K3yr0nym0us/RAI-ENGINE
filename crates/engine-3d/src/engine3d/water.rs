//! Liquid cube: water as a volume that rests where the geometry holds it.
//!
//! Each column of an XZ grid has a floor (raycast on the static geometry) and,
//! when wet, a water level. Sources only add volume: a priority flood decides
//! which columns it covers, so merged cubes share their water, closed basins
//! raise their level and open ground is covered up to a reach that grows with
//! every cube. Nothing is simulated while at rest: the water wakes when a
//! source or the static geometry changes (see `rest`).

mod constants;
mod floors;
pub mod mass;
mod mesh;
mod model;
mod rest;
mod shore;
mod solver;
mod state;
mod system;
#[cfg(test)]
mod tests;

pub use constants::{
    CUBE_CELLS, DEFAULT_CELL_SIZE, DEFAULT_COHESION, DEFAULT_LIQUID_COLOR, DEFAULT_VISCOSITY,
    LIQUID_WIRE, MAX_AWAKE_BODIES, MAX_BODY_COLUMNS, MAX_CUBES_PER_SOURCE, MAX_SOURCES,
    MAX_TOTAL_COLUMNS, MAX_TOTAL_CUBES, REACH_PER_CUBE, TICK_INTERVAL,
};
pub use floors::Column;
pub use mass::{MASS_WIRE, MAX_MASS_WATERS, MassWater, MassWaters};
pub use model::{WaterLimit, WaterSource, WaterStats};
pub use solver::WetColumn;
pub use system::WaterSystem;
