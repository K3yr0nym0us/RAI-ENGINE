use super::*;

impl State {
    pub fn cmd_scripts(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::LoadSceneVisualScript {
                scene_id,
                source,
            }) => {
                log::info!("[IPC] LoadSceneVisualScript: scene_id={}", scene_id);
                self.play_scenes.scripts.insert(scene_id, source.clone());
                if let Err(e) = self.handle_load_scene_visual_script(scene_id, &source) {
                    log::error!("[scene_script] Error: {e}");
                    send_event(&EngineEvent::Error {
                        message: format!("Error en script de escena: {e}"),
                    });
                }
            }
            EngineCommand::Common(EngineCommandCommon::EvalRhaiSnippet { source }) => {
                self.handle_rhai_snippet(&source);
            }
            EngineCommand::Common(EngineCommandCommon::LoadScript {
                id,
                script_id,
                name,
                source,
            }) => {
                if let Err(e) = self.script_engine.attach_script(id, &script_id, &source) {
                    log::error!("[scripting] Error cargando script '{}': {}", script_id, e);
                    send_event(&EngineEvent::Error {
                        message: format!("Error en script '{script_id}': {e}"),
                    });
                } else {
                    use crate::engine3d::entity_save_meta::ScriptSourceRecord;
                    let list = self.save_registry.script_sources.entry(id).or_default();
                    if let Some(existing) = list.iter_mut().find(|s| s.id == script_id) {
                        existing.name = name;
                        existing.source = source;
                    } else {
                        list.push(ScriptSourceRecord {
                            id: script_id,
                            name,
                            source,
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetControlBindings { id, bindings }) => {
                if bindings.keyboard_mouse.is_empty() && bindings.gamepad.is_empty() {
                    self.control_bindings_by_entity.remove(&id);
                } else {
                    self.control_bindings_by_entity.insert(id, bindings);
                }
                self.script_engine.clear_control_script_cache();
            }
            EngineCommand::Common(EngineCommandCommon::RunControlScript {
                id,
                control_key,
                name,
                source,
            }) => {
                self.execute_control_script(id, &control_key, &name, &source);
            }
            EngineCommand::Common(EngineCommandCommon::UnloadScript { id }) => {
                log::info!("[IPC] UnloadScript: entity_id={}", id);
                self.script_engine.detach_entity(id);
                self.save_registry.script_sources.remove(&id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetFootstepSetting { key, value },
            )) => {
                if !self.set_footstep_setting(&key, value) {
                    log::warn!("[footstep] ajuste desconocido: {key}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetFootstepEntity {
                    id,
                    enabled,
                    intensity,
                },
            )) => {
                self.set_footstep_entity(id, enabled, intensity);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetBiomeFootsteps { sounds },
            )) => {
                self.set_biome_footsteps(sounds);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetMudFootstep { sound },
            )) => {
                self.footsteps.mud_sound = sound.trim().to_string();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetSurfaceTextures { snow, mud },
            )) => {
                self.set_surface_textures(snow, mud);
            }
            other => return Some(other),
        }
        None
    }
}
