//! Engine glue: ticking, mesh upload and the messages of the water.

use glam::Vec3;

use crate::engine3d::ecs::{MeshComponent, MeshLocalAabb, NonSelectable, SurfacePbr, Transform};
use crate::engine3d::ipc::{EngineEvent, SaveParticleEmitterSnapshot, send_event};

use super::constants::{
    MAX_BODY_COLUMNS, MAX_SOURCES, MAX_TOTAL_COLUMNS, MAX_TOTAL_CUBES, liquid_depth_ramp_rgba,
    liquid_surface_rgb,
};
use super::model::WaterSource;

impl crate::engine3d::engine::State {
    /// Adds or replaces a water source.
    pub fn water_add_source(
        &mut self,
        source: WaterSource,
        cell_size: f32,
        color: [f32; 3],
        viscosity: f32,
        cohesion: f32,
    ) {
        self.water.set_cohesion(cohesion);
        self.water
            .add_liquid_source(source, cell_size, color, viscosity);
        self.water_step_once();
    }

    pub fn water_remove_source(&mut self, id: u64) {
        self.water.remove_source(id);
        self.water_step_once();
    }

    pub fn water_clear(&mut self) {
        self.water.clear();
        self.water.mass.clear_elements();
        self.water_step_once();
    }

    /// Engine update. Water at rest is not computed, meshed nor uploaded.
    pub fn water_tick(&mut self, dt: f32) {
        self.water.clock = (self.water.clock + dt) % 3600.0;
        let rate = |clock: f32| (clock / super::constants::TICK_INTERVAL) as i64;
        self.mass_water_tick(rate(self.water.clock) != rate(self.water.clock - dt));
        let mut stale = self.water.advance(&self.physics, dt);
        if !self.water.is_empty() {
            let eye = self.camera_world_position();
            stale |= self.water.update_detail(eye);
        }
        if stale {
            self.water_sync_mesh();
        }
        self.water_report_limits();
    }

    /// Computes what it can right after an edit or a scene load.
    pub fn water_step_once(&mut self) {
        if self.water.run_step(&self.physics) {
            self.water_sync_mesh();
        }
        self.water_report_limits();
    }

    /// Computes all the water again, once the geometry it rests on is complete.
    pub fn water_resettle(&mut self) {
        if !self.water.is_empty() {
            self.water.resettle();
            self.water_step_once();
        }
    }

    fn water_report_limits(&mut self) {
        for limit in self.water.take_limits() {
            log::warn!("[agua] {}", limit.message());
            send_event(&EngineEvent::WaterLimit {
                message: limit.message().to_string(),
            });
        }
    }

    /// Answers `query_water`, optionally about one point.
    pub fn water_send_state(&mut self, position: Option<[f32; 3]>) {
        let surface = position.and_then(|p| self.water.surface_at(p[0], p[2]));
        let mut sources = Vec::new();
        self.water_export_into(&mut sources);
        send_event(&EngineEvent::WaterState {
            sources,
            bodies: self.water.body_count(),
            columns: self.water.cell_count(),
            volume_m3: self.water.volume(),
            cube_volume_m3: self.water.cube_volume(),
            settled: self.water.is_asleep(),
            surface_level: surface.map(|s| s.0),
            floor_level: surface.map(|s| s.1),
            max_sources: MAX_SOURCES,
            max_cubes: MAX_TOTAL_CUBES,
            max_body_columns: MAX_BODY_COLUMNS,
            max_columns: MAX_TOTAL_COLUMNS,
        });
    }

    /// Tint of the screen while the camera is under water.
    pub(crate) fn underwater_tint(&self, eye: Vec3) -> Option<[f32; 3]> {
        self.water.depth_at(eye)?;
        Some(liquid_surface_rgb(self.water.color_at(eye.x, eye.z)))
    }

    /// Depth tint texture, packed once per liquid color.
    fn water_ramp_texture(&mut self) -> Option<usize> {
        let color = self.water.color();
        if let Some((seen, index)) = self.water.ramp_tex
            && seen == color
        {
            return Some(index);
        }
        let ramp = liquid_depth_ramp_rgba(color);
        match self.texture_array.pack(&self.vulkan, &ramp, 1, 64) {
            Ok(layer) => {
                let index = self.tex_layers.len();
                self.tex_layers.push(layer);
                self.water.ramp_tex = Some((color, index));
                Some(index)
            }
            Err(error) => {
                log::error!("[agua] no se pudo crear la textura de profundidad: {error}");
                None
            }
        }
    }

    /// Uploads the surface into new buffers (the old ones are retired once the
    /// frames in flight finish, so the GPU is never waited on).
    fn water_sync_mesh(&mut self) {
        let alive = self
            .water
            .entity
            .is_some_and(|entity| self.world.entities().contains(&entity));
        if !alive {
            // A scene reset dropped the entity, its mesh and texture slots.
            self.water.entity = None;
            self.water.mesh_idx = None;
            self.water.ramp_tex = None;
            if self.water.cell_count() == 0 {
                return;
            }
        }
        let (vertices, indices, min, max) = self.water.build_mesh();
        self.water.stats.mesh_vertices = vertices.len();
        self.water.stats.mesh_indices = indices.len();
        let Some(tex_idx) = self.water_ramp_texture() else {
            return;
        };
        let mesh =
            crate::engine3d::mesh::upload_dynamic(&self.vulkan, &vertices, &indices, "water");
        let mesh_idx = match self.water.mesh_idx.filter(|&i| i < self.meshes.len()) {
            Some(index) => {
                self.meshes[index] = mesh;
                index
            }
            None => {
                self.meshes.push(mesh);
                self.water.mesh_idx = Some(self.meshes.len() - 1);
                self.meshes.len() - 1
            }
        };
        let aabb = MeshLocalAabb {
            min: Vec3::from(min),
            max: Vec3::from(max),
        };
        let entity = match self.water.entity {
            Some(entity) => entity,
            None => {
                let entity = self.world.spawn(Some("WaterSurface"));
                self.world.insert(
                    entity,
                    Transform {
                        position: Vec3::ZERO,
                        ..Default::default()
                    },
                );
                self.world.insert(entity, NonSelectable);
                // Dielectric 1.33, semi-transparent; roughness 0.15 widens the
                // sun highlight and stays under the reflective gate (<= 0.35).
                self.world.insert(
                    entity,
                    SurfacePbr {
                        roughness: 0.15,
                        metallic: 0.0,
                        ior: 1.33,
                        opacity: 0.48,
                    },
                );
                self.water.entity = Some(entity);
                entity
            }
        };
        self.world
            .insert(entity, MeshComponent { mesh_idx, tex_idx });
        self.world.insert(entity, aabb);
    }

    /// Las fuentes van en el mismo snapshot que los emisores (la UI las lista
    /// juntas) con material `liquid_cube`.
    pub fn water_export_into(&self, emitters: &mut Vec<SaveParticleEmitterSnapshot>) {
        self.water.export_into(emitters);
        self.mass_water_export_into(emitters);
    }
}
