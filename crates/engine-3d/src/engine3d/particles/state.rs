use super::{EmitterConfig, MaterialKind};
impl crate::engine3d::engine::State {
    /// Alta o reemplazo de un emisor por IPC: preset del material + overrides opcionales.
    /// La UI (F5) asigna ids altos vía `id` para editar/borrar sin eco del motor.
    #[allow(clippy::too_many_arguments)]
    pub fn add_particle_emitter(
        &mut self,
        material: MaterialKind,
        position: [f32; 3],
        radius: Option<f32>,
        rate: Option<f32>,
        max_particles: Option<u32>,
        velocity: Option<[f32; 3]>,
        size: Option<f32>,
        life: Option<f32>,
        gravity: Option<f32>,
        drag: Option<f32>,
        turbulence: Option<f32>,
        ground_y: Option<f32>,
        billboard: Option<u32>,
        cohesion: Option<f32>,
        wind: Option<[f32; 2]>,
        ground_collision: Option<bool>,
        accumulate: Option<bool>,
        splash: Option<bool>,
        color: Option<[f32; 3]>,
        id: Option<u64>,
    ) -> u64 {
        let mut config = match material {
            MaterialKind::Fire => EmitterConfig::fire_demo(),
            MaterialKind::Smoke => EmitterConfig::smoke(),
            MaterialKind::Fog => EmitterConfig::scene_fog(),
            MaterialKind::Rain => {
                let mut config = EmitterConfig::rain(1.0, 1.0, 0.0);
                config.follow_camera = false; // emisor manual: usa la posición pedida
                config
            }
            MaterialKind::Snow => {
                let mut config = EmitterConfig::snow(1.0, 1.0, 0.0);
                config.follow_camera = false;
                config
            }
            // F4: presets granulares reales (arena/agua con suelo y salpicadura).
            MaterialKind::Sand => EmitterConfig::sand(),
            MaterialKind::Water => EmitterConfig::water(),
            MaterialKind::Sun => EmitterConfig::sun(position, 0.5),
        };
        config.material = material;
        config.origin = position;
        if let Some(color) = color {
            // El preset define la curva alfa; el color configurable solo cambia
            // el RGB, manteniendo el desvanecimiento y el brillo del borde.
            let start_alpha = config.color_start[3];
            let end_alpha = config.color_end[3];
            let channel = |value: f32| value.clamp(0.0, 1.0);
            config.color_start = [
                channel(color[0]),
                channel(color[1]),
                channel(color[2]),
                start_alpha,
            ];
            let end_ratio = |index: usize| {
                let start = config.color_start[index];
                if start.abs() > 1.0e-4 {
                    config.color_end[index] / start
                } else {
                    0.65
                }
            };
            let ratios = [end_ratio(0), end_ratio(1), end_ratio(2)];
            config.color_end = [
                channel(color[0]) * ratios[0],
                channel(color[1]) * ratios[1],
                channel(color[2]) * ratios[2],
                end_alpha,
            ];
        }
        if let Some(value) = radius {
            config.radius = value;
        }
        if let Some(value) = rate {
            config.rate = value;
        }
        if let Some(value) = max_particles {
            config.max_particles = value;
        }
        if let Some(value) = velocity {
            config.velocity = value;
        }
        if let Some(value) = size {
            config.size = value;
        }
        if let Some(value) = life {
            config.life = value;
        }
        if let Some(value) = gravity {
            config.gravity = value;
        }
        if let Some(value) = drag {
            config.drag = value;
        }
        if let Some(value) = turbulence {
            config.turbulence = value;
        }
        if let Some(value) = ground_y {
            config.ground_y = value;
        }
        if let Some(value) = billboard {
            config.billboard_mode = value;
        }
        if let Some(value) = cohesion {
            config.cohesion = value.clamp(0.0, 1.0);
        }
        if let Some(value) = wind {
            config.wind = value;
        }
        if let Some(value) = ground_collision {
            config.ground_collision = value;
        }
        if let Some(value) = accumulate {
            config.accumulate = value;
        }
        if let Some(value) = splash {
            config.splash = value;
        }
        self.particles.add_or_with_id(id, config)
    }

    /// Restaura partículas desde el `world.particles` del snapshot (carga de escena).
    pub fn restore_particles_from_value(&mut self, value: &serde_json::Value) {
        match serde_json::from_value::<crate::engine3d::ipc::SaveParticlesSnapshot>(value.clone()) {
            Ok(snapshot) => {
                self.particles.restore(&snapshot);
                // Las fuentes de agua viven en el snapshot de partículas pero no
                // son emisores GPU: se restauran en su propio sistema.
                let water: Vec<_> = snapshot
                    .emitters
                    .iter()
                    .filter(|saved| saved.material == crate::engine3d::water::LIQUID_WIRE)
                    .collect();
                for saved in water {
                    self.water.add_source(
                        saved.id,
                        saved.position,
                        saved
                            .cell_size
                            .unwrap_or(crate::engine3d::water::DEFAULT_CELL_SIZE),
                    );
                }
                if !snapshot
                    .emitters
                    .iter()
                    .any(|saved| saved.material == crate::engine3d::water::LIQUID_WIRE)
                {
                    self.water.clear();
                } else {
                    self.water_step_once();
                }
            }
            Err(error) => log::warn!("[partículas] snapshot ilegible, se descarta: {error}"),
        }
    }
}
