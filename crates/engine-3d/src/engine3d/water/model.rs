use super::floors::Column;
use super::shore::Reach;
use super::solver::WetColumn;

/// Water placed in the scene. Only the sources are saved: where the water
/// rests follows from them and the geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterSource {
    pub id: u64,
    pub position: [f32; 3],
    /// Number of water cubes (volume).
    pub amount: f32,
    /// Fill the basin around `position` up to this height instead.
    pub fill_level: Option<f32>,
}

impl WaterSource {
    pub(super) fn column(&self, cell_size: f32) -> Column {
        (
            (self.position[0] / cell_size).floor() as i32,
            (self.position[2] / cell_size).floor() as i32,
        )
    }
}

/// Water that shares volume: one or more merged sources.
#[derive(Default)]
pub(super) struct Body {
    /// Sorted source ids.
    pub sources: Vec<u64>,
    pub cells: Vec<WetColumn>,
    /// Shape before the last change, drawn while flowing into the new one.
    pub previous: Vec<WetColumn>,
    /// Circle that limits the spread on open ground, and the ones of the
    /// shape before the last change.
    pub reach: Option<Reach>,
    pub previous_reaches: Vec<Reach>,
    /// Columns looked at, to know which geometry changes matter.
    pub bounds: Option<(Column, Column)>,
    /// Must be computed again.
    pub dirty: bool,
}

/// A limit that was reached; reported once to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterLimit {
    Sources,
    Volume,
    Area,
    BasinOpen,
}

impl WaterLimit {
    pub fn message(self) -> &'static str {
        match self {
            Self::Sources => "Water limit: too many water cubes in the scene",
            Self::Volume => "Water limit: the maximum water volume was reached",
            Self::Area => "Water limit: the body of water is too large",
            Self::BasinOpen => "Water cannot be filled here: the basin is not closed",
        }
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct WaterStats {
    /// Bodies computed since the scene was loaded.
    pub solves: u64,
    pub cells: usize,
    pub bodies: usize,
    pub mesh_vertices: usize,
    pub mesh_indices: usize,
}
