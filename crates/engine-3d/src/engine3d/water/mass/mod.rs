//! Mass water: water in bulk (lakes, rivers, seas) that is never simulated.
//!
//! A body is a grid of columns, each with its floor and its surface level, in
//! tiles that are meshed on their own (culling and distance LOD). Placed
//! elements get their columns from the topmost terrain surface under their
//! area, so enclosed air (caves) is never filled; worldgen lakes and rivers
//! arrive with their columns already computed by the plugin.

pub mod mesh;
mod state;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet, VecDeque};

use crate::engine3d::config_3d::physics_3d::StaticSolids;
use crate::engine3d::ecs::EntityId;

/// Wire of the element in the emitter list and the saved scene.
pub const MASS_WIRE: &str = "mass_water";
/// Elements placed by the user.
pub const MAX_MASS_WATERS: usize = 16;
/// Columns of one tile side.
pub const TILE: i32 = 32;
/// Columns along the longest side of an element: larger areas use larger
/// columns, so their cost does not grow with their size.
const MAX_SIDE_COLUMNS: f32 = 512.0;
/// Shallower columns are dry.
pub(super) const WET: f32 = 0.05;
/// Columns a terrain edit may add to a generated body.
const MAX_EDIT_GROWTH: usize = 4096;

/// A placed body of mass water.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassWater {
    pub id: u64,
    /// Center of the area; `y` is where it was placed (its marker).
    pub position: [f32; 3],
    /// Width and length (m). Zero on either reaches the limits of the world.
    pub size: [f32; 2],
    /// World height of the surface.
    pub level: f32,
    pub color: [f32; 3],
}

impl MassWater {
    /// `[min_x, min_z, max_x, max_z]` inside the world.
    pub fn rect(&self, world: [f32; 4]) -> [f32; 4] {
        if self.size[0] <= 0.0 || self.size[1] <= 0.0 {
            return world;
        }
        let half = [self.size[0] * 0.5, self.size[1] * 0.5];
        [
            (self.position[0] - half[0]).max(world[0]),
            (self.position[2] - half[1]).max(world[1]),
            (self.position[0] + half[0]).min(world[2]),
            (self.position[2] + half[1]).min(world[3]),
        ]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MassColumn {
    pub floor: f32,
    /// Surface; `NEG_INFINITY` where the body has no water.
    pub level: f32,
    /// Downstream direction scaled to `-127..=127`; zero in still water.
    pub flow: [i8; 2],
}

impl MassColumn {
    pub(super) const EMPTY: Self = Self {
        floor: f32::NEG_INFINITY,
        level: f32::NEG_INFINITY,
        flow: [0, 0],
    };

    pub fn wet(&self) -> bool {
        self.level > self.floor + WET
    }
}

pub(super) struct Tile {
    pub columns: Vec<MassColumn>,
    pub entity: Option<EntityId>,
    pub mesh_idx: Option<usize>,
    /// Columns per mesh cell (1, 2 or 4).
    pub stride: i32,
    /// The mesh no longer matches the columns.
    pub dirty: bool,
    /// The floors have to be read from the terrain.
    pub pending: bool,
}

impl Default for Tile {
    fn default() -> Self {
        Self {
            columns: vec![MassColumn::EMPTY; (TILE * TILE) as usize],
            entity: None,
            mesh_idx: None,
            stride: 1,
            dirty: true,
            pending: false,
        }
    }
}

pub(super) struct MassBody {
    /// Element that owns it; `None` for the water of the generated world.
    pub id: Option<u64>,
    pub cell: f32,
    /// World XZ of the corner of column `(0, 0)`.
    pub origin: [f32; 2],
    pub color: [f32; 3],
    /// Water outside this rectangle is neither drawn nor swum in.
    pub clip: [f32; 4],
    pub tiles: BTreeMap<(i32, i32), Tile>,
}

fn split((x, z): (i32, i32)) -> ((i32, i32), usize) {
    (
        (x.div_euclid(TILE), z.div_euclid(TILE)),
        (z.rem_euclid(TILE) * TILE + x.rem_euclid(TILE)) as usize,
    )
}

fn neighbours((x, z): (i32, i32)) -> [(i32, i32); 4] {
    [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)]
}

impl MassBody {
    pub fn index(&self, x: f32, z: f32) -> (i32, i32) {
        (
            ((x - self.origin[0]) / self.cell).floor() as i32,
            ((z - self.origin[1]) / self.cell).floor() as i32,
        )
    }

    pub fn center(&self, (x, z): (i32, i32)) -> (f32, f32) {
        (
            self.origin[0] + (x as f32 + 0.5) * self.cell,
            self.origin[1] + (z as f32 + 0.5) * self.cell,
        )
    }

    fn inside_clip(&self, column: (i32, i32)) -> bool {
        let (x, z) = self.center(column);
        x >= self.clip[0] && z >= self.clip[1] && x <= self.clip[2] && z <= self.clip[3]
    }

    pub fn get(&self, column: (i32, i32)) -> MassColumn {
        let (tile, at) = split(column);
        self.tiles
            .get(&tile)
            .map_or(MassColumn::EMPTY, |t| t.columns[at])
    }

    /// The column when it holds water inside the clip.
    pub fn wet(&self, column: (i32, i32)) -> Option<MassColumn> {
        let cell = self.get(column);
        (cell.wet() && self.inside_clip(column)).then_some(cell)
    }

    pub fn set(&mut self, column: (i32, i32), value: MassColumn) {
        let (tile, at) = split(column);
        self.tiles.entry(tile).or_default().columns[at] = value;
        self.redraw_around(column);
    }

    /// Marks the tiles whose mesh looks at this column.
    fn redraw_around(&mut self, (x, z): (i32, i32)) {
        for dx in [-4, 0, 4] {
            for dz in [-4, 0, 4] {
                let (tile, _) = split((x + dx, z + dz));
                if let Some(tile) = self.tiles.get_mut(&tile) {
                    tile.dirty = true;
                }
            }
        }
    }

    /// Empty tiles of a placed element, to be filled from the terrain.
    pub fn element(water: &MassWater, world: [f32; 4]) -> Self {
        let rect = water.rect(world);
        let (width, length) = (rect[2] - rect[0], rect[3] - rect[1]);
        let cell = (width.max(length) / MAX_SIDE_COLUMNS).ceil().max(1.0);
        let mut body = Self {
            id: Some(water.id),
            cell,
            origin: [rect[0], rect[1]],
            color: water.color,
            clip: rect,
            tiles: BTreeMap::new(),
        };
        if width > 0.0 && length > 0.0 {
            let last = body.index(rect[2] - 1.0e-3, rect[3] - 1.0e-3);
            for tx in 0..=last.0.div_euclid(TILE) {
                for tz in 0..=last.1.div_euclid(TILE) {
                    let tile = Tile {
                        pending: true,
                        ..Tile::default()
                    };
                    body.tiles.insert((tx, tz), tile);
                }
            }
        }
        body
    }

    /// Reads the floors of one tile; `floor` is the topmost terrain height.
    pub fn fill_tile(
        &mut self,
        key: (i32, i32),
        level: f32,
        mut floor: impl FnMut(f32, f32) -> Option<f32>,
    ) {
        let mut columns = vec![MassColumn::EMPTY; (TILE * TILE) as usize];
        for (at, column) in columns.iter_mut().enumerate() {
            let index = (
                key.0 * TILE + at as i32 % TILE,
                key.1 * TILE + at as i32 / TILE,
            );
            if !self.inside_clip(index) {
                continue;
            }
            let (x, z) = self.center(index);
            // No terrain: the ground plane at zero, or open water under it.
            let height = floor(x, z).unwrap_or(if level > 0.0 { 0.0 } else { level - 5.0 });
            *column = MassColumn {
                floor: height,
                level,
                flow: [0, 0],
            };
        }
        if let Some(tile) = self.tiles.get_mut(&key) {
            tile.columns = columns;
            tile.pending = false;
        }
        self.redraw_around((key.0 * TILE, key.1 * TILE));
        self.redraw_around((key.0 * TILE + TILE - 1, key.1 * TILE + TILE - 1));
    }

    /// Terrain changed under `area` (`[min_x, min_z, max_x, max_z]`) of a
    /// generated body: floors are read again and the water reaches the ground
    /// that now lies below the level next to it (up to a limit: it does not
    /// flow).
    pub fn reshape(&mut self, area: [f32; 4], mut floor: impl FnMut(f32, f32) -> Option<f32>) {
        let first = self.index(area[0], area[1]);
        let last = self.index(area[2], area[3]);
        let mut edited = Vec::new();
        for x in first.0..=last.0 {
            for z in first.1..=last.1 {
                let column = (x, z);
                let mut value = self.get(column);
                // Columns without water are only read next to it.
                if !value.level.is_finite()
                    && !neighbours(column).iter().any(|&n| self.get(n).wet())
                {
                    continue;
                }
                let (wx, wz) = self.center(column);
                if let Some(height) = floor(wx, wz) {
                    value.floor = height;
                    self.set(column, value);
                    edited.push(column);
                }
            }
        }
        let mut queue: VecDeque<(i32, i32)> = edited.into();
        let mut grown = HashSet::new();
        while let Some(column) = queue.pop_front() {
            let here = self.get(column);
            if here.level.is_finite() || !self.inside_clip(column) {
                continue;
            }
            let Some(source) = neighbours(column)
                .iter()
                .map(|&n| self.get(n))
                .filter(MassColumn::wet)
                .reduce(|a, b| if a.level <= b.level { a } else { b })
            else {
                continue;
            };
            let (x, z) = self.center(column);
            let height = if here.floor.is_finite() {
                here.floor
            } else {
                floor(x, z).unwrap_or(f32::INFINITY)
            };
            if height < source.level - WET && grown.len() < MAX_EDIT_GROWTH {
                grown.insert(column);
                self.set(
                    column,
                    MassColumn {
                        floor: height,
                        level: source.level,
                        flow: source.flow,
                    },
                );
                queue.extend(neighbours(column));
            }
        }
    }

    pub fn wet_columns(&self) -> usize {
        self.tiles
            .values()
            .flat_map(|t| &t.columns)
            .filter(|c| c.wet())
            .count()
    }
}

/// Every body of mass water of the scene.
#[derive(Default)]
pub struct MassWaters {
    pub(super) elements: Vec<MassWater>,
    pub(super) bodies: Vec<MassBody>,
    /// Terrain colliders the floors were read from.
    pub(super) terrain: StaticSolids,
    /// World rectangle the bodies are clipped to.
    pub(super) world: [f32; 4],
    /// Entities and meshes of removed tiles, released on the next update.
    pub(super) retired: Vec<(Option<EntityId>, Option<usize>)>,
    pub(super) free_meshes: Vec<usize>,
    pub(super) surfaces: HashSet<EntityId>,
    /// Depth tint texture of each color in use.
    pub(super) ramps: Vec<([f32; 3], usize)>,
}

impl MassWaters {
    pub fn elements(&self) -> &[MassWater] {
        &self.elements
    }

    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }

    pub fn is_surface(&self, entity: EntityId) -> bool {
        self.surfaces.contains(&entity)
    }

    pub fn surface_entities(&self) -> impl Iterator<Item = EntityId> {
        self.surfaces.iter().copied()
    }

    pub fn is_surface_mesh(&self, mesh_idx: usize) -> bool {
        self.bodies
            .iter()
            .flat_map(|b| b.tiles.values())
            .any(|t| t.mesh_idx == Some(mesh_idx))
    }

    /// Wet columns of every body.
    pub fn wet_columns(&self) -> usize {
        self.bodies.iter().map(MassBody::wet_columns).sum()
    }

    /// Highest water over a point: `(level, floor, color)`.
    pub fn surface_at(&self, x: f32, z: f32) -> Option<(f32, f32, [f32; 3])> {
        self.bodies
            .iter()
            .filter_map(|body| {
                let column = body.wet(body.index(x, z))?;
                Some((column.level, column.floor, body.color))
            })
            .reduce(|a, b| if a.0 >= b.0 { a } else { b })
    }

    /// The renderer dropped every entity, mesh and texture: draw again.
    pub fn forget_gpu(&mut self) {
        self.retired.clear();
        self.surfaces.clear();
        self.free_meshes.clear();
        self.ramps.clear();
        for tile in self.bodies.iter_mut().flat_map(|b| b.tiles.values_mut()) {
            tile.entity = None;
            tile.mesh_idx = None;
            tile.dirty = true;
        }
    }

    fn retire(&mut self, index: usize) {
        let body = self.bodies.remove(index);
        self.retired
            .extend(body.tiles.values().map(|t| (t.entity, t.mesh_idx)));
    }

    /// Replaces the element with this id, or removes it (`None`). Returns the
    /// one that was there.
    pub fn put(&mut self, id: u64, water: Option<MassWater>) -> Option<MassWater> {
        let old = self
            .elements
            .iter()
            .position(|e| e.id == id)
            .map(|i| self.elements.remove(i));
        if let Some(index) = self.bodies.iter().position(|b| b.id == Some(id)) {
            self.retire(index);
        }
        if let Some(water) = water {
            self.elements.push(water);
            self.bodies.push(MassBody::element(&water, self.world));
        }
        old
    }

    pub fn clear_elements(&mut self) {
        let ids: Vec<u64> = self.elements.iter().map(|e| e.id).collect();
        for id in ids {
            self.put(id, None);
        }
    }

    pub fn clear_generated(&mut self) {
        while let Some(index) = self.bodies.iter().position(|b| b.id.is_none()) {
            self.retire(index);
        }
    }

    /// Water of a generated world, from columns in the plugin's grid moved by
    /// `offset`.
    pub fn set_generated(
        &mut self,
        columns: &[rai_plugin_api::WgWaterColumn],
        cell: f32,
        offset: [f32; 3],
        color: [f32; 3],
    ) {
        self.clear_generated();
        if columns.is_empty() {
            return;
        }
        let mut body = MassBody {
            id: None,
            cell,
            origin: [offset[0], offset[2]],
            color,
            clip: self.world,
            tiles: BTreeMap::new(),
        };
        for c in columns {
            let (tile, at) = split((c.x, c.z));
            body.tiles.entry(tile).or_default().columns[at] = MassColumn {
                floor: c.floor + offset[1],
                level: c.level + offset[1],
                flow: c.flow.map(|v| (v.clamp(-1.0, 1.0) * 127.0) as i8),
            };
        }
        self.bodies.push(body);
    }

    /// Moves the world limits: placed bodies are built again (a sea follows
    /// them), generated water is only clipped.
    pub fn set_world(&mut self, world: [f32; 4]) {
        if self.world == world {
            return;
        }
        self.world = world;
        for element in self.elements.clone() {
            self.put(element.id, Some(element));
        }
        for body in self.bodies.iter_mut().filter(|b| b.id.is_none()) {
            body.clip = world;
            body.tiles.values_mut().for_each(|t| t.dirty = true);
        }
    }
}
