use glam::Vec3;

use crate::engine3d::ecs::{MeshComponent, MeshLocalAabb, NonSelectable, SurfacePbr, Transform};
use crate::engine3d::ipc::SaveParticleEmitterSnapshot;

use super::constants::liquid_depth_ramp_rgba;

impl crate::engine3d::engine::State {
    /// Alta desde el ghost del viewport. Se snapped a la rejilla; el primer
    /// step ya consulta el suelo y recoloca la fuente si cae dentro del terreno.
    #[allow(clippy::too_many_arguments)]
    pub fn water_add_source(
        &mut self,
        id: u64,
        position: [f32; 3],
        cell_size: f32,
        color: [f32; 3],
        viscosity: f32,
        cohesion: f32,
    ) {
        self.water
            .add_liquid_source(id, position, cell_size, color, viscosity, cohesion);
        self.water_step_once();
    }

    pub fn water_remove_source(&mut self, id: u64) {
        self.water.remove_source(id);
        self.water_step_once();
    }

    pub fn water_clear(&mut self) {
        self.water.clear();
        self.water_step_once();
    }

    /// B5 — entrega al solver de partículas la nube de puntos que representa
    /// el terreno, para que sus paredes dejen de ser una caja genérica.
    #[allow(dead_code)]
    pub fn water_feed_boundary_to_solver(
        &mut self,
        solver: &mut crate::engine3d::particles::fluid::FluidSolver,
    ) {
        if self.water.terrain.dirty {
            let floors = std::mem::take(&mut self.water.floor_cache);
            let cell = self.water.cell_size();
            self.water.terrain.rebuild(&floors, cell, cell * 0.5);
            self.water.floor_cache = floors;
        }
        solver.set_terrain_boundary(self.water.terrain.points(), self.water.terrain.volumes());
    }

    /// Avance del autómata a 5 Hz, enganchado al update del motor. El agua en
    /// reposo no se simula, ni se vuelve a mallar ni a subir.
    pub fn water_tick(&mut self, dt: f32) {
        let camera = self.camera_world_position();
        if let Some(alpha) = self.water.advance(&self.physics, dt, camera) {
            self.water_sync_mesh(alpha);
        }
    }

    /// Ejecuta un tick tras editar las fuentes. Público en el crate para la
    /// restauración de escenas desde `particles::restore_particles_from_value`.
    pub fn water_step_once(&mut self) {
        // alpha=0: justo después del tick se dibuja el estado anterior, para
        // que la transición arranque desde donde estaba y no haya salto.
        if self.water.run_step(&self.physics) {
            self.water_sync_mesh(0.0);
        }
        if self.water.terrain.dirty {
            // El muestreo del terreno es caro: solo se hace cuando se invalida.
            // Se mueve el mapa para no clonarlo.
            let floors = std::mem::take(&mut self.water.floor_cache);
            let cell = self.water.cell_size();
            self.water.terrain.rebuild(&floors, cell, cell * 0.5);
            self.water.floor_cache = floors;
        }
        self.water.stats.terrain_points = self.water.terrain.points().len();
    }

    /// Textura-rampa de tinte por profundidad (ver `liquid_depth_ramp_rgba`):
    /// se empaqueta una sola vez por color de líquido y se reutiliza en cada
    /// frame, igual que la caché de colores planos del plane tool.
    fn ensure_water_depth_ramp_texture(&mut self, color: [f32; 3]) -> usize {
        if self.water.surface_ramp_color == Some(color)
            && let Some(tex_idx) = self.water.surface_ramp_tex
        {
            return tex_idx;
        }
        let ramp = liquid_depth_ramp_rgba(color);
        let tex_idx = self.tex_layers.len();
        let block_layer = self.texture_array.pack(&self.vulkan, &ramp, 1, 64).unwrap();
        self.tex_layers.push(block_layer);
        self.water.surface_ramp_color = Some(color);
        self.water.surface_ramp_tex = Some(tex_idx);
        tex_idx
    }

    /// Espera a que la GPU termine los frames en vuelo antes de reescribir en el
    /// sitio la malla dinámica del agua. Los VBO/IBO son `CpuToGpu` mapeados y
    /// el frame anterior puede seguir dibujándolos; se llama solo cuando la
    /// geometría cambia de verdad (tick, edición o frame de animación).
    fn wait_water_gpu_idle(&self) {
        if let Err(error) = unsafe { self.vulkan.device().device_wait_idle() } {
            log::error!(
                "[water] no se pudo esperar a la GPU antes de actualizar la malla: {error}"
            );
        }
    }

    /// Sube la geometría resultante y la deja dibujándose como entidad estática.
    fn water_sync_mesh(&mut self, alpha: f32) {
        // LOD global por distancia: el ojo es el mismo que usa el render
        // (`camera_world_position`) y el paso se elige una vez para todo el
        // charco a partir de su centro; sin histéresis (ver
        // `water_lod_step_for_distance`).
        let lod_step = self.water.lod_step_for_camera(self.camera_world_position());
        let (vertices, indices, min, max) =
            self.water
                .build_mesh(&self.water.floor_cache, alpha, lod_step);
        self.water
            .record_mesh_stats(vertices.len(), indices.len(), lod_step);
        let mesh_idx = if let Some(index) = self
            .water
            .mesh_idx
            .filter(|&index| index < self.meshes.len())
        {
            // Durante la animación esto ocurre cada frame: reutilizar los
            // buffers evita crear/destruir memoria Vulkan 60 veces por segundo.
            // Antes de reescribirlos en el sitio hay que drenar la GPU: el frame
            // anterior puede seguir leyendo la misma memoria mapeada.
            self.wait_water_gpu_idle();
            if !self.meshes[index].update_dynamic(&vertices, &indices) {
                // El drop del buffer viejo está diferido en `SharedGpu` (GPU-RETIRE);
                // el nuevo se escribe entero antes de exponerlo en `meshes`.
                self.meshes[index] = crate::engine3d::mesh::upload_dynamic(
                    &self.vulkan,
                    &vertices,
                    &indices,
                    "water",
                );
            }
            index
        } else {
            let index = self.meshes.len();
            self.meshes.push(crate::engine3d::mesh::upload_dynamic(
                &self.vulkan,
                &vertices,
                &indices,
                "water",
            ));
            self.water.mesh_idx = Some(index);
            index
        };
        // El color viene del líquido configurado con el tinte del preset `water`
        // de la demo de reflejos, extendido en rampa por profundidad: el
        // vértice lleva la suya en `uv.y` (orilla clara/translúcida, hondo
        // saturado/opaco). La rampa se cachea por color, así que pedirla cada
        // frame es solo comparar el RGB configurado.
        let tex_idx = self.ensure_water_depth_ramp_texture(self.water.color);
        self.water.tex_idx = Some(tex_idx);
        if let Some(entity) = self.water.entity {
            self.world
                .insert(entity, MeshComponent { mesh_idx, tex_idx });
            if let Some(aabb) = self.world.get_mut::<MeshLocalAabb>(entity) {
                aabb.min = Vec3::from(min);
                aabb.max = Vec3::from(max);
            } else {
                self.world.insert(
                    entity,
                    MeshLocalAabb {
                        min: Vec3::from(min),
                        max: Vec3::from(max),
                    },
                );
            }
        } else {
            let entity = self.world.spawn(Some("WaterSurface"));
            self.world
                .insert(entity, MeshComponent { mesh_idx, tex_idx });
            self.world.insert(
                entity,
                Transform {
                    position: Vec3::ZERO,
                    ..Default::default()
                },
            );
            self.world.insert(
                entity,
                MeshLocalAabb {
                    min: Vec3::from(min),
                    max: Vec3::from(max),
                },
            );
            self.world.insert(entity, NonSelectable);
            self.world.insert(
                entity,
                // Como el preset `water` de la demo de reflejos (dieléctrico
                // 1.33, semitransparencia de 0.48) pero con roughness 0.15 en
                // vez de espejo perfecto: el lóbulo especular del sol se
                // ensancha a una banda visible al mover la cámara (un espejo
                // plano solo destella en el ángulo exacto y el resto parece
                // plástico). Sigue bajo el gate reflectivo (≤0.35) y el soporte
                // SSR mínimo (0.20).
                SurfacePbr {
                    roughness: 0.15,
                    metallic: 0.0,
                    ior: 1.33,
                    opacity: 0.48,
                },
            );
            self.water.entity = Some(entity);
        }
    }

    /// Las fuentes van en el mismo snapshot que los emisores (la UI las lista
    /// juntas) con material `liquid_cube` y su tamaño de celda.
    pub fn water_export_into(&self, emitters: &mut Vec<SaveParticleEmitterSnapshot>) {
        self.water.export_into(emitters);
    }
}
