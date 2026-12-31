//! Engine glue of the mass water: elements, terrain coverage, tile meshes.

use std::time::{Duration, Instant};

use glam::Vec3;
use rapier3d::prelude::ColliderHandle;

use crate::engine3d::config_3d::lod_transition::hysteresis_level;
use crate::engine3d::config_3d::physics_3d::StaticSolids;
use crate::engine3d::ecs::{MeshComponent, MeshLocalAabb, NonSelectable, SurfacePbr, Transform};
use crate::engine3d::ipc::{EngineEvent, SaveParticleEmitterSnapshot, send_event};
use crate::engine3d::water::constants::{DEFAULT_LIQUID_COLOR, liquid_depth_ramp_rgba};

use super::{MASS_WIRE, MAX_MASS_WATERS, MassWater, TILE, mesh};

/// Main thread time per frame for floors and for meshes.
const FILL_BUDGET: Duration = Duration::from_millis(3);
const MESH_BUDGET: Duration = Duration::from_millis(3);
/// Columns per cell of a tile: 1, 2 and 4 for the model LOD levels, with the
/// models' hysteresis. Empty `thresholds` (LOD off) keep full detail.
fn stride_for(distance: f32, current: i32, thresholds: &[f32]) -> i32 {
    let level = current.max(1).trailing_zeros() as usize;
    1 << hysteresis_level(level, distance, thresholds)
}

fn snapshot_of(water: &MassWater) -> SaveParticleEmitterSnapshot {
    SaveParticleEmitterSnapshot {
        id: water.id,
        material: MASS_WIRE.to_string(),
        position: water.position,
        fill_level: Some(water.level),
        area: Some(water.size),
        color: Some(water.color),
        enabled: true,
        soft: true,
        ..Default::default()
    }
}

impl crate::engine3d::engine::State {
    /// Adds or replaces a mass water element. Returns `false` when rejected.
    pub fn mass_water_set(&mut self, mut water: MassWater, track_undo: bool) -> bool {
        let finite = water.position.iter().all(|v| v.is_finite())
            && water.level.is_finite()
            && water.size.iter().all(|v| v.is_finite());
        let exists = self.water.mass.elements.iter().any(|e| e.id == water.id);
        if !finite || (!exists && self.water.mass.elements.len() >= MAX_MASS_WATERS) {
            log::warn!("[agua] masa de agua rechazada (máximo {MAX_MASS_WATERS})");
            send_event(&EngineEvent::WaterLimit {
                message: "Water limit: too many mass water elements in the scene".to_string(),
            });
            return false;
        }
        water.size = water.size.map(|v| v.clamp(0.0, 4096.0));
        water.color = water.color.map(|c| c.clamp(0.0, 1.0));
        self.mass_water_sync_world();
        let old = self.water.mass.put(water.id, Some(water));
        if track_undo && old != Some(water) {
            self.push_undo_mass_water(water.id, old);
        }
        true
    }

    pub fn mass_water_remove(&mut self, id: u64, track_undo: bool) {
        let old = self.water.mass.put(id, None);
        if track_undo && old.is_some() {
            self.push_undo_mass_water(id, old);
        }
        self.mass_water_release();
    }

    fn push_undo_mass_water(&mut self, id: u64, previous: Option<MassWater>) {
        if self.is_applying_undo || self.restoring_save_manifest {
            return;
        }
        self.redo_stack.clear();
        self.undo_stack
            .push(crate::engine3d::engine::UndoAction::MassWater { id, previous });
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    /// Undo and redo: swaps the element and tells the editor about it.
    pub fn mass_water_revert(&mut self, id: u64, previous: Option<MassWater>) -> Option<MassWater> {
        self.mass_water_sync_world();
        let current = self.water.mass.put(id, previous);
        self.mass_water_release();
        send_event(&EngineEvent::MassWaterRestored {
            id,
            element: previous.map(|water| Box::new(snapshot_of(&water))),
        });
        current
    }

    fn mass_water_sync_world(&mut self) {
        let b = self.world_bounds_3d;
        self.water
            .mass
            .set_world([b.min_x(), b.min_z(), b.max_x(), b.max_z()]);
    }

    /// Installs the lakes and rivers of the generated world. They take the
    /// color of the water the user placed, if any.
    pub(crate) fn mass_water_set_generated(
        &mut self,
        columns: &[rai_plugin_api::WgWaterColumn],
        cell: f32,
    ) {
        // Terrain already in place is not an edit.
        self.mass_water_sync_world();
        self.water.mass.terrain = self.mass_water_terrain();
        let color = if self.water.is_empty() {
            DEFAULT_LIQUID_COLOR
        } else {
            self.water.color()
        };
        let offset = self.worldgen.scene_offset.to_array();
        self.water.mass.set_generated(columns, cell, offset, color);
        log::info!("[agua] lagos y ríos: {} columnas", columns.len());
    }

    pub(crate) fn mass_water_clear_generated(&mut self) {
        self.water.mass.clear_generated();
        self.mass_water_release();
    }

    /// Removes every body with its entities, before the scene is cleared (ids
    /// are reused afterwards).
    pub(crate) fn mass_water_drop(&mut self) {
        self.water.mass.clear_elements();
        self.water.mass.clear_generated();
        self.mass_water_release();
    }

    fn mass_water_terrain(&self) -> StaticSolids {
        let chunks = self.worldgen.spawned.values().map(|c| c.entity_id);
        self.physics
            .entity_solids(chunks.chain(self.ground_entity_id()))
    }

    /// Despawns what removed bodies left behind.
    fn mass_water_release(&mut self) {
        for (entity, mesh_idx) in std::mem::take(&mut self.water.mass.retired) {
            if let Some(entity) = entity
                && self.water.mass.surfaces.remove(&entity)
            {
                self.world.despawn(entity);
            }
            if let Some(index) = mesh_idx.filter(|&i| i < self.meshes.len()) {
                // Drops the buffers of the tile, keeping the other indices.
                self.meshes[index] = crate::engine3d::mesh::upload_dynamic(
                    &self.vulkan,
                    &[crate::engine3d::mesh::Vertex {
                        position: [0.0; 3],
                        normal: [0.0, 1.0, 0.0],
                        uv: [0.0; 2],
                        tangent: [1.0, 0.0, 0.0, 1.0],
                    }; 3],
                    &[0, 0, 0],
                    "mass-water-freed",
                );
                self.water.mass.free_meshes.push(index);
            }
        }
    }

    /// Frame update: nothing but the LOD check while the water is still.
    pub(crate) fn mass_water_tick(&mut self, check: bool) {
        if self.water.mass.is_empty() && self.water.mass.retired.is_empty() {
            return;
        }
        // The terrain is incomplete while the world is generated.
        if self.worldgen_is_generating() {
            return;
        }
        self.mass_water_sync_world();
        if check {
            self.mass_water_sync_terrain();
            self.mass_water_update_lod();
        }
        self.mass_water_fill();
        self.mass_water_release();
        self.mass_water_build_meshes();
    }

    fn mass_water_sync_terrain(&mut self) {
        let terrain = self.mass_water_terrain();
        if terrain == self.water.mass.terrain {
            return;
        }
        let old = std::mem::replace(&mut self.water.mass.terrain, terrain.clone());
        let changed: Vec<[f32; 4]> = old
            .iter()
            .filter(|&(handle, stamp)| terrain.get(handle) != Some(stamp))
            .chain(
                terrain
                    .iter()
                    .filter(|&(handle, stamp)| old.get(handle) != Some(stamp)),
            )
            .map(|(_, s)| [s.min.x, s.min.z, s.max.x, s.max.z])
            .collect();
        let handles: Vec<ColliderHandle> = terrain.keys().copied().collect();
        let physics = &self.physics;
        for body in &mut self.water.mass.bodies {
            if body.id.is_none() {
                for &area in &changed {
                    body.reshape(area, |x, z| physics.top_surface(&handles, x, z));
                }
                continue;
            }
            let span = body.cell * TILE as f32;
            let origin = body.origin;
            for (&(tx, tz), tile) in &mut body.tiles {
                let (x, z) = (origin[0] + tx as f32 * span, origin[1] + tz as f32 * span);
                tile.pending |= changed
                    .iter()
                    .any(|a| a[0] <= x + span && a[2] >= x && a[1] <= z + span && a[3] >= z);
            }
        }
    }

    /// Reads the floors of pending tiles of placed elements.
    fn mass_water_fill(&mut self) {
        let started = Instant::now();
        let mass = &mut self.water.mass;
        let physics = &self.physics;
        for body in &mut mass.bodies {
            let Some(element) = mass.elements.iter().find(|e| Some(e.id) == body.id) else {
                continue;
            };
            let level = element.level;
            let pending: Vec<(i32, i32)> = body
                .tiles
                .iter()
                .filter(|(_, t)| t.pending)
                .map(|(&key, _)| key)
                .collect();
            for key in pending {
                if started.elapsed() >= FILL_BUDGET {
                    return;
                }
                let span = body.cell * TILE as f32;
                let x = body.origin[0] + key.0 as f32 * span;
                let z = body.origin[1] + key.1 as f32 * span;
                let handles: Vec<ColliderHandle> = mass
                    .terrain
                    .iter()
                    .filter(|(_, s)| {
                        s.min.x <= x + span && s.max.x >= x && s.min.z <= z + span && s.max.z >= z
                    })
                    .map(|(&handle, _)| handle)
                    .collect();
                body.fill_tile(key, level, |x, z| physics.top_surface(&handles, x, z));
            }
        }
    }

    fn mass_water_update_lod(&mut self) {
        let eye = self.camera_world_position();
        let (thresholds, levels) = self.lod_thresholds();
        let thresholds = &thresholds[..levels.min(2)];
        for body in &mut self.water.mass.bodies {
            let span = body.cell * TILE as f32;
            let origin = body.origin;
            for (&(tx, tz), tile) in &mut body.tiles {
                let gap = |p: f32, min: f32| (min - p).max(p - min - span).max(0.0);
                let distance = gap(eye.x, origin[0] + tx as f32 * span)
                    .hypot(gap(eye.z, origin[1] + tz as f32 * span));
                let stride = stride_for(distance, tile.stride, thresholds);
                if stride != tile.stride {
                    tile.stride = stride;
                    tile.dirty = true;
                }
            }
        }
    }

    fn mass_water_ramp(&mut self, color: [f32; 3]) -> Option<usize> {
        if let Some(&(_, index)) = self.water.mass.ramps.iter().find(|r| r.0 == color) {
            return Some(index);
        }
        let ramp = liquid_depth_ramp_rgba(color);
        match self.texture_array.pack(&self.vulkan, &ramp, 1, 64) {
            Ok(layer) => {
                let index = self.tex_layers.len();
                self.tex_layers.push(layer);
                self.water.mass.ramps.push((color, index));
                Some(index)
            }
            Err(error) => {
                log::error!("[agua] no se pudo crear la textura de profundidad: {error}");
                None
            }
        }
    }

    fn mass_water_build_meshes(&mut self) {
        let eye = self.camera_world_position();
        let mut queue: Vec<(f32, usize, (i32, i32))> = Vec::new();
        for (index, body) in self.water.mass.bodies.iter().enumerate() {
            let span = body.cell * TILE as f32;
            for (&key, _) in body.tiles.iter().filter(|(_, t)| t.dirty && !t.pending) {
                let x = body.origin[0] + (key.0 as f32 + 0.5) * span;
                let z = body.origin[1] + (key.1 as f32 + 0.5) * span;
                queue.push(((x - eye.x).hypot(z - eye.z), index, key));
            }
        }
        queue.sort_by(|a, b| a.0.total_cmp(&b.0));
        let started = Instant::now();
        for (_, index, key) in queue {
            if started.elapsed() >= MESH_BUDGET {
                break;
            }
            self.mass_water_build_tile(index, key);
        }
    }

    fn mass_water_build_tile(&mut self, index: usize, key: (i32, i32)) {
        let body = &self.water.mass.bodies[index];
        let Some(tile) = body.tiles.get(&key) else {
            return;
        };
        let (stride, color) = (tile.stride, body.color);
        let (entity, mesh_idx) = (tile.entity, tile.mesh_idx);
        let built = mesh::build(body, key, stride);
        let mut placed = (entity, mesh_idx);
        if built.indices.is_empty() {
            if entity.is_some() || mesh_idx.is_some() {
                self.water.mass.retired.push(placed);
                self.mass_water_release();
                placed = (None, None);
            }
        } else {
            let Some(tex_idx) = self.mass_water_ramp(color) else {
                return;
            };
            let gpu = crate::engine3d::mesh::upload_dynamic(
                &self.vulkan,
                &built.vertices,
                &built.indices,
                "mass-water",
            );
            let slot = mesh_idx
                .or_else(|| self.water.mass.free_meshes.pop())
                .filter(|&i| i < self.meshes.len());
            let slot = match slot {
                Some(slot) => {
                    self.meshes[slot] = gpu;
                    slot
                }
                None => {
                    self.meshes.push(gpu);
                    self.meshes.len() - 1
                }
            };
            let entity = entity.unwrap_or_else(|| {
                let entity = self.world.spawn(Some("WaterSurface"));
                self.world.insert(
                    entity,
                    Transform {
                        position: Vec3::ZERO,
                        ..Default::default()
                    },
                );
                self.world.insert(entity, NonSelectable);
                // Much more opaque than the liquid cube: the depth ramp already
                // carries the alpha, and a second cut left only the grey bed.
                self.world.insert(
                    entity,
                    SurfacePbr {
                        roughness: 0.15,
                        metallic: 0.0,
                        ior: 1.33,
                        opacity: 0.9,
                    },
                );
                self.water.mass.surfaces.insert(entity);
                entity
            });
            let (min, max) = built.bounds();
            self.world.insert(
                entity,
                MeshComponent {
                    mesh_idx: slot,
                    tex_idx,
                },
            );
            self.world.insert(
                entity,
                MeshLocalAabb {
                    min: Vec3::from(min),
                    max: Vec3::from(max),
                },
            );
            placed = (Some(entity), Some(slot));
        }
        if let Some(tile) = self.water.mass.bodies[index].tiles.get_mut(&key) {
            (tile.entity, tile.mesh_idx) = placed;
            tile.dirty = false;
        }
    }

    /// Replaces the elements with those of a saved scene.
    pub(crate) fn mass_water_restore(&mut self, emitters: &[SaveParticleEmitterSnapshot]) {
        self.water.mass.clear_elements();
        for saved in emitters.iter().filter(|s| s.material == MASS_WIRE) {
            let water = MassWater {
                id: saved.id,
                position: saved.position,
                size: saved.area.unwrap_or([0.0, 0.0]),
                level: saved.fill_level.unwrap_or(saved.position[1]),
                color: saved.color.unwrap_or(DEFAULT_LIQUID_COLOR),
            };
            self.mass_water_set(water, false);
        }
    }

    pub(crate) fn mass_water_export_into(&self, emitters: &mut Vec<SaveParticleEmitterSnapshot>) {
        emitters.extend(self.water.mass.elements.iter().map(snapshot_of));
    }
}
