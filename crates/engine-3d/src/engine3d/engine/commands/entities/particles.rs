use super::super::*;
use rai_engine_core::scripting::ParticleEmitterPatch;

impl State {
    pub(super) fn cmd_entities_particles(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::AddParticleEmitter {
                    material,
                    position,
                    enabled,
                    radius,
                    rate,
                    max_particles,
                    velocity,
                    spread,
                    size,
                    size_variation,
                    life,
                    life_variation,
                    gravity,
                    drag,
                    turbulence,
                    ground_y,
                    spin,
                    billboard,
                    cohesion,
                    wind,
                    ground_collision,
                    accumulate,
                    splash,
                    bounciness,
                    friction,
                    size_end,
                    stretch,
                    color,
                    intensity,
                    range,
                    cast_shadows,
                    light_enabled,
                    flicker,
                    soft,
                    softness,
                    id,
                },
            )) => match crate::engine3d::particles::MaterialKind::from_wire(&material) {
                Some(material) => {
                    let patch = ParticleEmitterPatch {
                        enabled,
                        position: None,
                        radius,
                        rate,
                        max_particles,
                        velocity,
                        spread,
                        size,
                        size_variation,
                        life,
                        life_variation,
                        gravity,
                        drag,
                        turbulence,
                        cohesion,
                        ground_y,
                        spin,
                        wind,
                        billboard,
                        intensity,
                        soft,
                        softness,
                        ground_collision,
                        accumulate,
                        splash,
                        bounciness,
                        friction,
                        size_end,
                        stretch,
                        color,
                        range,
                        cast_shadows,
                        light_enabled,
                        flicker,
                    };
                    let replacing = id.is_some_and(|id| self.particles.contains(id));
                    let new_id = self.add_particle_emitter(material, position, &patch, id);
                    if replacing {
                        log::info!("[partículas] emisor {material:?} actualizado (id {new_id})");
                    } else {
                        log::info!("[partículas] emisor {material:?} creado (id {new_id})");
                    }
                }
                None => {
                    log::warn!("[partículas] material IPC no reconocido: {material}");
                }
            },
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::SetParticleEmitter {
                    id,
                    enabled,
                    position,
                    radius,
                    rate,
                    max_particles,
                    velocity,
                    spread,
                    size,
                    size_variation,
                    life,
                    life_variation,
                    gravity,
                    drag,
                    turbulence,
                    ground_y,
                    spin,
                    billboard,
                    cohesion,
                    wind,
                    ground_collision,
                    accumulate,
                    splash,
                    bounciness,
                    friction,
                    size_end,
                    stretch,
                    color,
                    intensity,
                    range,
                    cast_shadows,
                    light_enabled,
                    flicker,
                    soft,
                    softness,
                },
            )) => {
                let patch = ParticleEmitterPatch {
                    enabled,
                    position,
                    radius,
                    rate,
                    max_particles,
                    velocity,
                    spread,
                    size,
                    size_variation,
                    life,
                    life_variation,
                    gravity,
                    drag,
                    turbulence,
                    cohesion,
                    ground_y,
                    spin,
                    wind,
                    billboard,
                    intensity,
                    soft,
                    softness,
                    ground_collision,
                    accumulate,
                    splash,
                    bounciness,
                    friction,
                    size_end,
                    stretch,
                    color,
                    range,
                    cast_shadows,
                    light_enabled,
                    flicker,
                };
                if self.set_particle_emitter(id, &patch) {
                    log::info!("[partículas] emisor {id} actualizado");
                } else {
                    log::warn!("[partículas] emisor {id} no encontrado");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::RemoveParticleEmitter { id },
            )) => {
                if self.particles.remove(id) {
                    if self.hovered_emitter == Some(id) {
                        self.hovered_emitter = None;
                    }
                    log::info!("[partículas] emisor {id} eliminado");
                } else {
                    log::warn!("[partículas] emisor {id} no encontrado");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::ClearParticleEmitters,
            )) => {
                self.particles.clear();
                self.hovered_emitter = None;
                self.water_clear();
                log::info!("[partículas] emisores eliminados");
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::AddWaterSource {
                    position,
                    cell_size,
                    amount,
                    fill_level,
                    color,
                    viscosity,
                    cohesion,
                    id,
                },
            )) => {
                let id = id.unwrap_or_else(|| self.water.next_source_id());
                let source = crate::engine3d::water::WaterSource {
                    id,
                    position,
                    amount,
                    fill_level,
                };
                self.water_add_source(source, cell_size, color, viscosity, cohesion);
                log::info!(
                    "[agua] fuente {id} colocada en {position:?} ({amount:.1} cubos, celda {cell_size:.2} m, {} columnas)",
                    self.water.cell_count()
                );
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(ParticlesCommand::ClearWater)) => {
                self.water_clear();
                log::info!("[agua] agua eliminada");
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::AddMassWater {
                    position,
                    size,
                    level,
                    color,
                    id,
                },
            )) => {
                let id = id.unwrap_or_else(|| {
                    // Above the default ids of both kinds of water.
                    let first = self.water.next_source_id();
                    self.water
                        .mass
                        .elements()
                        .iter()
                        .filter(|w| w.id >= first)
                        .map(|w| w.id.saturating_add(1))
                        .fold(first, u64::max)
                });
                let water = crate::engine3d::water::MassWater {
                    id,
                    position,
                    size,
                    level: level.unwrap_or(position[1] + 1.0),
                    color,
                };
                if self.mass_water_set(water, true) {
                    log::info!(
                        "[agua] masa de agua {id}: nivel {:.2}, área {size:?}",
                        water.level
                    );
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::RemoveMassWater { id },
            )) => {
                self.mass_water_remove(id, true);
                if self.hovered_emitter == Some(id) {
                    self.hovered_emitter = None;
                }
                log::info!("[agua] masa de agua {id} eliminada");
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::QueryWater { position },
            )) => {
                self.water_send_state(position);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::RemoveWaterSource { id },
            )) => {
                self.water_remove_source(id);
                if self.hovered_emitter == Some(id) {
                    self.hovered_emitter = None;
                }
                log::info!("[agua] fuente {id} eliminada");
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Particles(
                ParticlesCommand::SetParticleEnvironment {
                    kind,
                    intensity,
                    fall_speed,
                    wind_x,
                },
            )) => {
                let intensity = intensity.unwrap_or(1.0);
                let fall_speed = fall_speed.unwrap_or(1.0);
                let wind_x = wind_x.unwrap_or(0.0);
                let wind_note = if wind_x != 0.0 {
                    format!(", viento {wind_x:+.1} m/s")
                } else {
                    String::new()
                };
                let fall_note = if fall_speed != 1.0 {
                    format!(" · caída ×{fall_speed:.1}")
                } else {
                    String::new()
                };
                match kind.as_str() {
                    "none" | "clear" => {
                        self.particles
                            .set_weather(None, intensity, fall_speed, wind_x);
                        log::info!("[clima] desactivado");
                    }
                    "rain" => {
                        self.particles.set_weather(
                            Some(crate::engine3d::particles::MaterialKind::Rain),
                            intensity,
                            fall_speed,
                            wind_x,
                        );
                        log::info!(
                            "[clima] lluvia (intensidad {intensity:.1}{fall_note}{wind_note})"
                        );
                    }
                    "snow" => {
                        self.particles.set_weather(
                            Some(crate::engine3d::particles::MaterialKind::Snow),
                            intensity,
                            fall_speed,
                            wind_x,
                        );
                        log::info!(
                            "[clima] nieve (intensidad {intensity:.1}{fall_note}{wind_note})"
                        );
                    }
                    "fog" => {
                        self.particles.set_weather(
                            Some(crate::engine3d::particles::MaterialKind::Fog),
                            intensity,
                            fall_speed,
                            wind_x,
                        );
                        log::info!("[clima] niebla (intensidad {intensity:.1})");
                    }
                    other => {
                        log::warn!("[clima] tipo IPC no reconocido: {other}");
                    }
                }
            }
            other => return Some(other),
        }
        None
    }
}
