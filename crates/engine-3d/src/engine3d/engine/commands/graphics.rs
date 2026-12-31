use super::*;

impl State {
    pub fn cmd_graphics(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetGraphicsTextureTier { tier },
            )) => {
                if let Some(t) =
                    crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier::from_wire(
                        &tier,
                    )
                {
                    self.set_graphics_texture_tier(t);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetReflectionTier { tier },
            )) => {
                log::info!("[reflexiones] IPC set_reflection_tier: {tier}");
                if let Some(t) =
                    crate::engine3d::config_3d::reflection_graphics::ReflectionTier::from_wire(
                        &tier,
                    )
                {
                    self.set_reflection_tier(t);
                } else {
                    log::warn!("[reflexiones] tier IPC no reconocido: {tier}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetReflectionMode { mode },
            )) => {
                if let Some(m) =
                    crate::engine3d::config_3d::reflection_graphics::ReflectionMode::from_wire(
                        &mode,
                    )
                {
                    self.set_reflection_mode(m);
                } else {
                    log::warn!("[reflexiones] modo IPC no reconocido: {mode}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetRtTier { tier },
            )) => {
                if let Some(t) =
                    crate::engine3d::config_3d::reflection_graphics::ReflectionTier::from_wire(
                        &tier,
                    )
                {
                    self.set_rt_tier(t);
                } else {
                    log::warn!("[reflexiones] tier RTX IPC no reconocido: {tier}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetReflectionProbes { enabled },
            )) => {
                log::info!("[reflexiones] IPC set_reflection_probes: {enabled}");
                self.set_reflection_probes(enabled);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SpawnReflectionProbe { position },
            )) => {
                log::info!("[reflexiones] IPC spawn_reflection_probe");
                if let Some(id) = self.spawn_reflection_probe(position) {
                    self.selected_entities.clear();
                    self.selected_entities.push(id);
                    self.selected_entity = Some(id);
                    self.send_entity_selected_event(id);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetReflectionDebugView { view },
            )) => {
                if let Some(v) =
                    crate::engine3d::config_3d::reflection_graphics::ReflectionDebugView::from_wire(
                        &view,
                    )
                {
                    self.set_reflection_debug_view(v);
                } else {
                    log::warn!("[reflexiones] vista debug IPC no reconocida: {view}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetSsrDebugMode { enabled },
            )) => {
                self.set_reflection_debug_view(if enabled {
                    crate::engine3d::config_3d::reflection_graphics::ReflectionDebugView::SsrDebug
                } else {
                    crate::engine3d::config_3d::reflection_graphics::ReflectionDebugView::Final
                });
                send_event(&EngineEvent::SsrDebugModeChanged { enabled });
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetShadowTier { tier },
            )) => {
                log::info!("[sombras] IPC set_shadow_tier: {tier}");
                if let Some(t) =
                    crate::engine3d::config_3d::shadow_graphics::ShadowTier::from_wire(&tier)
                {
                    self.set_shadow_tier(t);
                } else {
                    log::warn!("[sombras] tier IPC no reconocido: {tier}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetMsaaTier { tier },
            )) => {
                log::info!("[msaa] IPC set_msaa_tier: {tier}");
                if let Some(t) =
                    crate::engine3d::config_3d::msaa_graphics::MsaaTier::from_wire(&tier)
                {
                    self.set_msaa_tier(t);
                } else {
                    log::warn!("[msaa] tier IPC no reconocido: {tier}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetSsaaTier { tier },
            )) => {
                log::info!("[ssaa] IPC set_ssaa_tier: {tier}");
                if let Some(t) =
                    crate::engine3d::config_3d::ssaa_graphics::SsaaTier::from_wire(&tier)
                {
                    self.set_ssaa_tier(t);
                } else {
                    log::warn!("[ssaa] tier IPC no reconocido: {tier}");
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetWorldRadius { radius },
            )) => {
                let old_bounds = self.world_bounds_3d;
                self.set_world_bounds_3d_radius(radius);
                self.clamp_play_character_camera_to_bounds();
                self.worldgen_world_bounds_changed(old_bounds);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(RenderingCommand::SetTaa {
                enabled,
                blend,
                jitter_scale,
            })) => {
                // TAA IPC log suppressed
                self.set_taa(enabled, blend, jitter_scale);
                send_event(&EngineEvent::TaaChanged {
                    enabled,
                    blend,
                    jitter_scale,
                });
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetModelLod {
                    enabled,
                    lod1_distance_m,
                    lod2_distance_m,
                },
            )) => {
                self.set_model_lod(enabled, lod1_distance_m, lod2_distance_m);
                send_event(&EngineEvent::ModelLodChanged {
                    enabled: self.model_lod_enabled,
                    lod1_distance_m: self.model_lod1_distance_m,
                    lod2_distance_m: self.model_lod2_distance_m,
                });
            }
            EngineCommand::Common(EngineCommandCommon::SetDebugMode { show }) => {
                self.debug_mode = show;
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetCameraFov { fov_y },
            )) => {
                self.camera.fov_y = fov_y.clamp(0.1, std::f32::consts::FRAC_PI_2 - 0.01);
                if self.has_play_character() {
                    self.emit_play_character_view_changed(false);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetPlayEditorFrustumDistance { distance },
            )) => {
                self.fps_editor_frustum_distance = distance.clamp(0.5, 50.0);
                if self.has_play_character() {
                    self.emit_play_character_view_changed(false);
                }
            }
            other => return Some(other),
        }
        None
    }
}
