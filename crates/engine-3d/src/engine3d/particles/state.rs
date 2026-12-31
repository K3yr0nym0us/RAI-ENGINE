use super::{EmitterConfig, MaterialKind};
use rai_engine_core::scripting::ParticleEmitterPatch;

impl crate::engine3d::engine::State {
    /// Alta o reemplazo de un emisor por IPC: preset del material + overrides opcionales.
    /// La UI (F5) asigna ids altos vía `id` para editar/borrar sin eco del motor.
    pub fn add_particle_emitter(
        &mut self,
        material: MaterialKind,
        position: [f32; 3],
        patch: &ParticleEmitterPatch,
        id: Option<u64>,
    ) -> u64 {
        let position = if position.iter().all(|value| value.is_finite()) {
            position
        } else {
            [0.0; 3]
        };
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
            MaterialKind::Light => EmitterConfig::light(position),
        };
        config.material = material;
        config.origin = position;
        config.apply_patch(patch);
        self.particles.add_or_with_id(id, config)
    }

    /// Changes only the given keys of an existing emitter (3D).
    pub fn set_particle_emitter(&mut self, id: u64, patch: &ParticleEmitterPatch) -> bool {
        self.particles.patch_emitter(id, patch)
    }

    /// Restaura partículas desde el `world.particles` del snapshot (carga de escena).
    pub fn restore_particles_from_value(&mut self, value: &serde_json::Value) {
        match serde_json::from_value::<crate::engine3d::ipc::SaveParticlesSnapshot>(value.clone()) {
            Ok(snapshot) => {
                self.particles.restore(&snapshot);
                // Las fuentes de agua viven en el snapshot de partículas pero no
                // son emisores GPU: se restauran en su propio sistema.
                self.water.restore(&snapshot.emitters);
                self.mass_water_restore(&snapshot.emitters);
                self.water_step_once();
            }
            Err(error) => log::warn!("[partículas] snapshot ilegible, se descarta: {error}"),
        }
    }
}
