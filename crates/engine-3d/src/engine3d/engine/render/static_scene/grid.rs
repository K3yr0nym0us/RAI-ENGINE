//! Spatial grid of prebuilt instances: pure data, no engine state.
//!
//! Frustum, shadow-caster and distance LOD decisions are taken per cell, and
//! per entity only in cells that straddle a frustum plane or a LOD band.
//! Instances are kept grouped by batch key inside every cell, so a whole cell
//! is copied slice by slice.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use glam::Vec3;

use crate::engine3d::config_3d::lod_transition::{fresh_level, hysteresis_level, step_level};
use crate::engine3d::config_3d::model_lod::{BILLBOARD_LEVEL, lod_distance};
use crate::engine3d::ecs::{EntityHasher, EntityId, EntityMap};
use crate::engine3d::engine::render::batches::{PartitionedBatches, SceneInstanceBatch};
use crate::engine3d::engine::render::frustum::FrustumPlanes;
use crate::engine3d::engine::render::shadow_cull::{CasterRange, CasterVolume, push_range};
use crate::engine3d::mesh::InstanceData;
use crate::engine3d::texture::AlbedoArray;

/// Side of a grid cell on the ground plane.
pub(crate) const CELL_SIZE_M: f32 = 24.0;

/// Not drawn, drawn in the shadow pass only, drawn everywhere.
const OUT: u8 = 0;
const CASTER: u8 = 1;
const FORWARD: u8 = 2;

/// Which output list an instance belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum DrawClass {
    /// Opaque and casting a shadow.
    Caster,
    /// Opaque without shadow (sun, background, billboards).
    NoShadow,
    Blend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DrawKey {
    pub class: DrawClass,
    /// Full detail mesh; the variant of the level is resolved on assembly.
    pub mesh_idx: usize,
    pub layer: u32,
    pub probe: i32,
    pub albedo: AlbedoArray,
}

#[derive(Clone, Copy)]
pub(crate) struct Draw {
    pub key: DrawKey,
    pub inst: InstanceData,
}

/// Everything that is computed once for a static entity.
pub(crate) struct Item {
    pub id: EntityId,
    /// World bounds.
    pub center: Vec3,
    pub half: Vec3,
    /// Position of the transform, which picks the reflection probe.
    pub origin: Vec3,
    pub mesh_idx: usize,
    pub tex_idx: usize,
    /// Surface preset bits: ray tracing reads values no instance carries.
    pub surface: [u32; 4],
    /// Primary mesh and parts, drawn at levels 0 to 2.
    pub near: Vec<Draw>,
    /// Replaces them at the billboard level.
    pub billboard: Option<Draw>,
}

impl Item {
    fn fingerprint(&self) -> u64 {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for vector in [self.center, self.half, self.origin] {
            vector.to_array().map(f32::to_bits).hash(&mut hash);
        }
        (self.mesh_idx, self.tex_idx, self.surface).hash(&mut hash);
        for (far, draw) in self.draws() {
            far.hash(&mut hash);
            draw.key.hash(&mut hash);
            hash.write(bytemuck::bytes_of(&draw.inst));
        }
        hash.finish()
    }

    /// `(billboard level, draw)`.
    fn draws(&self) -> impl Iterator<Item = (bool, &Draw)> {
        self.near
            .iter()
            .map(|draw| (false, draw))
            .chain(self.billboard.iter().map(|draw| (true, draw)))
    }
}

/// Camera and light of a culling pass.
#[derive(Clone, Copy)]
pub(crate) struct View {
    pub frustum: FrustumPlanes,
    pub eye: Vec3,
    /// Where off screen casters can be; None without shadows.
    pub casters: Option<CasterVolume>,
    /// Start distances of levels 1, 2 and billboard.
    pub thresholds: [f32; 3],
    pub levels: usize,
}

/// An entity in a LOD cross-fade: it is drawn by the per-frame path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fading {
    pub id: EntityId,
    pub mesh_idx: usize,
    pub tex_idx: usize,
    pub level: u8,
    pub from: u8,
    pub progress: f32,
    pub forward: bool,
}

struct Slot {
    id: EntityId,
    center: Vec3,
    half: Vec3,
    origin: Vec3,
    mesh_idx: usize,
    tex_idx: usize,
    print: u64,
    /// Only meaningful while the cell is [`CellLod::Mixed`].
    level: u8,
    fade: Option<(u8, Instant)>,
    drawn: bool,
    /// Only meaningful while the cell is [`Cover::Partial`].
    code: u8,
}

/// Instances of one cell that share a batch key.
struct Group {
    key: DrawKey,
    far: bool,
    members: Vec<u32>,
    ids: Vec<EntityId>,
    instances: Vec<InstanceData>,
    /// Size of the largest member it has had.
    radius: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Cover {
    Hidden,
    Full,
    /// Off screen: every entity only casts.
    Casters,
    Partial,
}

#[derive(Clone, Copy, PartialEq)]
enum CellLod {
    /// Not on screen: whatever shows up takes its own level, unfaded.
    Unseen,
    /// Every entity at this level and none fading.
    Uniform(u8),
    Mixed,
}

#[derive(Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
    center_min: Vec3,
    center_max: Vec3,
    radius_min: f32,
    radius_max: f32,
}

impl Bounds {
    const EMPTY: Self = Self {
        min: Vec3::INFINITY,
        max: Vec3::NEG_INFINITY,
        center_min: Vec3::INFINITY,
        center_max: Vec3::NEG_INFINITY,
        radius_min: f32::INFINITY,
        radius_max: 0.0,
    };

    fn add(&mut self, center: Vec3, half: Vec3) {
        let radius = half.abs().max_element();
        self.min = self.min.min(center - half.abs());
        self.max = self.max.max(center + half.abs());
        self.center_min = self.center_min.min(center);
        self.center_max = self.center_max.max(center);
        self.radius_min = self.radius_min.min(radius);
        self.radius_max = self.radius_max.max(radius);
    }

    /// Range of [`lod_distance`] over the entities.
    fn distance_range(&self, eye: Vec3) -> (f32, f32) {
        let nearest = eye.clamp(self.center_min, self.center_max).distance(eye);
        let farthest = (eye - self.center_min)
            .abs()
            .max((eye - self.center_max).abs())
            .length();
        (
            (nearest - self.radius_max).max(0.0),
            (farthest - self.radius_min).max(0.0),
        )
    }
}

struct Cell {
    /// Cells separate meshes with a billboard, which have one more level.
    billboard: bool,
    slots: Vec<Slot>,
    groups: Vec<Group>,
    bounds: Bounds,
    bounds_stale: bool,
    cover: Cover,
    lod: CellLod,
}

impl Cell {
    fn new(billboard: bool) -> Self {
        Self {
            billboard,
            slots: Vec::new(),
            groups: Vec::new(),
            bounds: Bounds::EMPTY,
            bounds_stale: false,
            cover: Cover::Hidden,
            lod: CellLod::Unseen,
        }
    }

    /// Hands the cell level down to its entities.
    fn expand(&mut self) {
        if let CellLod::Uniform(level) = self.lod {
            for slot in &mut self.slots {
                slot.level = level;
                slot.fade = None;
                slot.drawn = true;
            }
            self.lod = CellLod::Mixed;
        }
    }

    fn code(&self, slot: &Slot) -> u8 {
        match self.cover {
            Cover::Full => FORWARD,
            Cover::Casters => CASTER,
            Cover::Hidden | Cover::Partial => slot.code,
        }
    }

    fn cull(&mut self, view: &View) {
        if self.bounds_stale {
            self.bounds = Bounds::EMPTY;
            for slot in &self.slots {
                self.bounds.add(slot.center, slot.half);
            }
            self.bounds_stale = false;
        }
        let center = (self.bounds.min + self.bounds.max) * 0.5;
        let half = (self.bounds.max - self.bounds.min) * 0.5;
        let casts = |center, half| {
            view.casters
                .is_some_and(|volume| volume.intersects_aabb(center, half))
        };
        if !view.frustum.intersects_aabb(center, half) {
            if casts(center, half) {
                self.cover = Cover::Casters;
            } else {
                self.cover = Cover::Hidden;
                self.lod = CellLod::Unseen;
            }
            return;
        }
        if view.frustum.contains_aabb(center, half) {
            self.cover = Cover::Full;
            return;
        }
        self.cover = Cover::Partial;
        for slot in &mut self.slots {
            slot.code = if view.frustum.intersects_aabb(slot.center, slot.half) {
                FORWARD
            } else if casts(slot.center, slot.half) {
                CASTER
            } else {
                OUT
            };
        }
    }

    fn update_lod(&mut self, view: &View, now: Instant, fading: &mut Vec<Fading>) {
        let count = view.levels.min(if self.billboard { 3 } else { 2 });
        let thresholds = &view.thresholds[..count];
        let (near, far) = self.bounds.distance_range(view.eye);
        let stays = |level: u8| {
            let level = usize::from(level);
            hysteresis_level(level, near, thresholds) == level
                && hysteresis_level(level, far, thresholds) == level
        };
        match self.lod {
            CellLod::Uniform(level) if stays(level) => return,
            CellLod::Uniform(_) => self.expand(),
            CellLod::Unseen => {
                let level = fresh_level(near, thresholds);
                if level == fresh_level(far, thresholds) {
                    self.lod = CellLod::Uniform(level as u8);
                    return;
                }
                for slot in &mut self.slots {
                    slot.fade = None;
                    slot.drawn = false;
                }
                self.lod = CellLod::Mixed;
            }
            CellLod::Mixed => {}
        }
        let cover = self.cover;
        let mut common: Option<u8> = None;
        let mut uniform = true;
        for slot in &mut self.slots {
            let code = match cover {
                Cover::Full => FORWARD,
                Cover::Casters => CASTER,
                Cover::Hidden | Cover::Partial => slot.code,
            };
            if code == OUT {
                slot.drawn = false;
                slot.fade = None;
                continue;
            }
            let distance = lod_distance(slot.center, slot.half, view.eye);
            if slot.drawn {
                let choice = step_level(&mut slot.level, &mut slot.fade, distance, thresholds, now);
                if let Some((from, progress)) = choice.fading {
                    fading.push(Fading {
                        id: slot.id,
                        mesh_idx: slot.mesh_idx,
                        tex_idx: slot.tex_idx,
                        level: slot.level,
                        from: from as u8,
                        progress,
                        forward: code == FORWARD,
                    });
                }
            } else {
                slot.level = fresh_level(distance, thresholds) as u8;
                slot.fade = None;
                slot.drawn = true;
            }
            uniform &= slot.fade.is_none() && common.is_none_or(|level| level == slot.level);
            common = Some(slot.level);
        }
        if uniform
            && let Some(level) = common
            && stays(level)
        {
            self.lod = CellLod::Uniform(level);
        }
    }

    /// Mixes into `hash` everything that decides what the cell emits.
    fn sign(&self, hash: &mut EntityHasher) {
        let lod = match self.lod {
            CellLod::Uniform(level) => level,
            CellLod::Unseen | CellLod::Mixed => u8::MAX,
        };
        hash.write_u8(match self.cover {
            Cover::Hidden => 0,
            Cover::Full => 1,
            Cover::Partial => 2,
            Cover::Casters => 3,
        });
        hash.write_u8(lod);
        if matches!(self.cover, Cover::Full | Cover::Casters) && lod != u8::MAX {
            return;
        }
        for slot in &self.slots {
            let mut state = self.code(slot);
            if lod == u8::MAX {
                state |= (slot.level << 2) | (u8::from(slot.fade.is_some()) << 4);
            }
            hash.write_u8(state);
        }
    }
}

/// Where the instances of a caster batch are.
pub(crate) struct CasterList {
    /// Full detail mesh, to draw coarser variants in far cascades.
    pub mesh_idx: usize,
    pub ranges: Vec<CasterRange>,
}

/// Batches assembled from the grid, kept between frames to reuse them.
#[derive(Default)]
pub(crate) struct Assembly {
    pub batches: PartitionedBatches,
    /// Shadow culling data of each batch of atches.opaque.
    pub casters: Vec<CasterList>,
    index: HashMap<(DrawKey, u8), usize>,
    /// `(grid revision, view signature)` they were built from.
    pub stamp: Option<(u64, u64)>,
}

impl Assembly {
    fn reset(&mut self) {
        let batches = &mut self.batches;
        for batch in batches
            .opaque
            .iter_mut()
            .chain(&mut batches.opaque_no_shadow)
            .chain(&mut batches.transparent)
        {
            batch.instances.clear();
            batch.entity_ids.clear();
            batch.forward_count = 0;
        }
        for list in &mut self.casters {
            list.ranges.clear();
        }
    }

    /// Appends instances of one cell; `area` covers all of them.
    fn push(
        &mut self,
        key: DrawKey,
        level: u8,
        variant: &impl Fn(usize, u8) -> usize,
        ids: &[EntityId],
        instances: &[InstanceData],
        area: CasterRange,
    ) {
        let list = match key.class {
            DrawClass::Caster => &mut self.batches.opaque,
            DrawClass::NoShadow => &mut self.batches.opaque_no_shadow,
            DrawClass::Blend => &mut self.batches.transparent,
        };
        let index = *self.index.entry((key, level)).or_insert_with(|| {
            list.push(SceneInstanceBatch {
                mesh_idx: variant(key.mesh_idx, level),
                texture_layer: key.layer,
                probe_layer: key.probe,
                lod: level,
                albedo: key.albedo,
                instances: Vec::new(),
                entity_ids: Vec::new(),
                forward_count: 0,
            });
            if key.class == DrawClass::Caster {
                self.casters.push(CasterList {
                    mesh_idx: key.mesh_idx,
                    ranges: Vec::new(),
                });
            }
            list.len() - 1
        });
        let batch = &mut list[index];
        if key.class == DrawClass::Caster {
            let range = CasterRange {
                start: batch.instances.len() as u32,
                count: instances.len() as u32,
                ..area
            };
            push_range(&mut self.casters[index].ranges, range);
        }
        batch.instances.extend_from_slice(instances);
        batch.entity_ids.extend_from_slice(ids);
    }
}

#[derive(Default)]
pub(crate) struct Grid {
    cells: Vec<Cell>,
    keys: HashMap<(i32, i32, bool), u32>,
    /// `(cell, slot)` of every entity.
    by_id: EntityMap<(u32, u32)>,
    revision: u64,
}

impl Grid {
    /// Bumped whenever an instance is added, changed or removed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn clear(&mut self) {
        self.cells.clear();
        self.keys.clear();
        self.by_id.clear();
        self.revision += 1;
    }

    fn cell_of(&mut self, center: Vec3, billboard: bool) -> u32 {
        let key = (
            (center.x / CELL_SIZE_M).floor() as i32,
            (center.z / CELL_SIZE_M).floor() as i32,
            billboard,
        );
        let cells = &mut self.cells;
        *self.keys.entry(key).or_insert_with(|| {
            cells.push(Cell::new(billboard));
            (cells.len() - 1) as u32
        })
    }

    /// Adds or replaces an entity; nothing changes when it is as it was.
    pub fn upsert(&mut self, item: Item) {
        let print = item.fingerprint();
        let cell_index = self.cell_of(item.center, item.billboard.is_some());
        let mut carried = None;
        if let Some(&(cell, slot)) = self.by_id.get(&item.id) {
            if cell == cell_index && self.cells[cell as usize].slots[slot as usize].print == print {
                return;
            }
            carried = self.take(item.id);
        }
        let cell = &mut self.cells[cell_index as usize];
        cell.expand();
        let slot_index = cell.slots.len() as u32;
        let (level, fade, drawn) = carried.unwrap_or((0, None, false));
        for (far, draw) in item.draws() {
            let found = cell
                .groups
                .iter()
                .position(|group| group.far == far && group.key == draw.key);
            let index = found.unwrap_or_else(|| {
                cell.groups.push(Group {
                    key: draw.key,
                    far,
                    members: Vec::new(),
                    ids: Vec::new(),
                    instances: Vec::new(),
                    radius: 0.0,
                });
                cell.groups.len() - 1
            });
            let group = &mut cell.groups[index];
            group.members.push(slot_index);
            group.ids.push(item.id);
            group.instances.push(draw.inst);
            group.radius = group.radius.max(item.half.abs().max_element());
        }
        cell.bounds.add(item.center, item.half);
        cell.slots.push(Slot {
            id: item.id,
            center: item.center,
            half: item.half,
            origin: item.origin,
            mesh_idx: item.mesh_idx,
            tex_idx: item.tex_idx,
            print,
            level,
            fade,
            drawn,
            code: OUT,
        });
        self.by_id.insert(item.id, (cell_index, slot_index));
        self.revision += 1;
    }

    pub fn remove(&mut self, id: EntityId) {
        self.take(id);
    }

    /// Removes an entity and returns its LOD state.
    fn take(&mut self, id: EntityId) -> Option<(u8, Option<(u8, Instant)>, bool)> {
        let (cell_index, slot_index) = self.by_id.remove(&id)?;
        let cell = &mut self.cells[cell_index as usize];
        cell.expand();
        let last = (cell.slots.len() - 1) as u32;
        for group in &mut cell.groups {
            let mut i = 0;
            while i < group.members.len() {
                if group.members[i] == slot_index {
                    group.members.swap_remove(i);
                    group.ids.swap_remove(i);
                    group.instances.swap_remove(i);
                    continue;
                }
                if group.members[i] == last {
                    group.members[i] = slot_index;
                }
                i += 1;
            }
        }
        cell.groups.retain(|group| !group.members.is_empty());
        let slot = cell.slots.swap_remove(slot_index as usize);
        if let Some(moved) = cell.slots.get(slot_index as usize) {
            self.by_id.insert(moved.id, (cell_index, slot_index));
        }
        cell.bounds_stale = true;
        self.revision += 1;
        let drawn = slot.drawn && cell.lod == CellLod::Mixed;
        Some((slot.level, slot.fade, drawn))
    }

    /// Level an entity is being drawn at, `None` while it is off screen.
    pub fn level_of(&self, id: EntityId) -> Option<u8> {
        let &(cell, slot) = self.by_id.get(&id)?;
        let cell = &self.cells[cell as usize];
        if cell.cover == Cover::Hidden {
            return None;
        }
        match cell.lod {
            CellLod::Unseen => None,
            CellLod::Uniform(level) => Some(level),
            CellLod::Mixed => {
                let slot = &cell.slots[slot as usize];
                slot.drawn.then_some(slot.level)
            }
        }
    }

    /// Height of the lowest entity, infinite without any.
    pub fn floor(&self) -> f32 {
        self.cells
            .iter()
            .filter(|cell| !cell.slots.is_empty())
            .fold(f32::INFINITY, |floor, cell| floor.min(cell.bounds.min.y))
    }

    /// Entities whose transform position satisfies `wanted`.
    pub fn ids_where(&self, wanted: impl Fn(Vec3) -> bool) -> impl Iterator<Item = EntityId> {
        self.cells
            .iter()
            .flat_map(|cell| &cell.slots)
            .filter(move |slot| wanted(slot.origin))
            .map(|slot| slot.id)
    }

    /// Culls and picks levels. Returns a signature that changes whenever the
    /// batches of [`Self::assemble`] would, and lists the cross-fades.
    pub fn update(&mut self, view: &View, now: Instant, fading: &mut Vec<Fading>) -> u64 {
        fading.clear();
        let mut hash = EntityHasher::default();
        for (index, cell) in self.cells.iter_mut().enumerate() {
            if cell.slots.is_empty() {
                cell.cover = Cover::Hidden;
                continue;
            }
            cell.cull(view);
            if cell.cover == Cover::Hidden {
                continue;
            }
            cell.update_lod(view, now, fading);
            hash.write_usize(index);
            cell.sign(&mut hash);
        }
        hash.finish()
    }

    /// Copies what the last [`Self::update`] chose. Casters that are off screen
    /// go after the forward prefix of their batch.
    pub fn assemble(&self, variant: impl Fn(usize, u8) -> usize, out: &mut Assembly) {
        out.reset();
        self.copy(FORWARD, &variant, out);
        let batches = &mut out.batches;
        for batch in batches
            .opaque
            .iter_mut()
            .chain(&mut batches.opaque_no_shadow)
            .chain(&mut batches.transparent)
        {
            batch.forward_count = batch.instances.len();
        }
        self.copy(CASTER, &variant, out);
    }

    fn copy(&self, wanted: u8, variant: &impl Fn(usize, u8) -> usize, out: &mut Assembly) {
        for cell in &self.cells {
            let skipped = match cell.cover {
                Cover::Hidden => true,
                Cover::Full => wanted == CASTER,
                Cover::Casters => wanted == FORWARD,
                Cover::Partial => false,
            };
            if skipped {
                continue;
            }
            let uniform = match cell.lod {
                CellLod::Uniform(level) => Some(level),
                CellLod::Unseen | CellLod::Mixed => None,
            };
            let center = (cell.bounds.min + cell.bounds.max) * 0.5;
            let half = (cell.bounds.max - cell.bounds.min) * 0.5;
            for group in &cell.groups {
                // Only vegetation is small enough, often enough, to be dropped.
                let radius = if cell.billboard {
                    group.radius
                } else {
                    f32::INFINITY
                };
                let area = CasterRange {
                    start: 0,
                    count: 0,
                    center,
                    half,
                    radius,
                };
                if wanted == CASTER && group.key.class != DrawClass::Caster {
                    continue;
                }
                if let Some(level) = uniform {
                    if group.far != (usize::from(level) == BILLBOARD_LEVEL) {
                        continue;
                    }
                    if cell.cover != Cover::Partial {
                        out.push(
                            group.key,
                            level,
                            variant,
                            &group.ids,
                            &group.instances,
                            area,
                        );
                        continue;
                    }
                }
                for (i, &member) in group.members.iter().enumerate() {
                    let slot = &cell.slots[member as usize];
                    if cell.code(slot) != wanted {
                        continue;
                    }
                    let level = match uniform {
                        Some(level) => level,
                        None if slot.fade.is_some() => continue,
                        None => slot.level,
                    };
                    if group.far != (usize::from(level) == BILLBOARD_LEVEL) {
                        continue;
                    }
                    let one = i..i + 1;
                    out.push(
                        group.key,
                        level,
                        variant,
                        &group.ids[one.clone()],
                        &group.instances[one],
                        area,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
