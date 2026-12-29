use super::*;

impl State {
    /// Reconfigura el swapchain de Ash al nuevo tamaño del viewport.
    pub fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        // The swapchain is recreated even at the same size (the
        // `Reconfigure` recovery path calls this with the current size);
        // only the HUD shape sync is skipped when nothing changed.
        let size_changed = self.size != new_size;
        self.size = new_size;
        if let Err(e) = self.vulkan.resize(new_size.width, new_size.height) {
            log::warn!(
                "[resize] no se pudo reconfigurar el swapchain: {}",
                first_line(&e.message)
            );
        }
        // The render-time Y transform (NDC buffer and egui pass) reads
        // the new size, so a live rebuild shows the preserved layout on
        // the very next frame.
        if size_changed && !self.player_ui_render_screen_layers().is_empty() {
            self.rebuild_player_ui_overlay_live();
        }
    }

    /// Fija el tamaño lógico del viewport sin tocar el swapchain.
    ///
    /// Lo usa el editor: el swapchain es de la ventana completa y la escena se dibuja
    /// en un sub-rectángulo, así que `State` solo necesita saber su tamaño.
    pub fn set_viewport_size(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 && self.size != new_size {
            self.size = new_size;
            // Embedded preview resized: same render-time transform.
            if !self.player_ui_render_screen_layers().is_empty() {
                self.rebuild_player_ui_overlay_live();
            }
        }
    }

    pub(super) fn editor_selection_flag(
        &self,
        entity_id: crate::engine3d::ecs::EntityId,
        is_selected: bool,
        is_hovered: bool,
    ) -> f32 {
        if self.preview_playing {
            // Aura del tooltip (flag 8.0): tinte del color elegido + rim.
            return if self.interaction_highlight_target == Some(entity_id) {
                8.0
            } else {
                0.0
            };
        }
        if self.socket_bone_pick_entity == Some(entity_id) {
            return 0.0;
        }
        if self.bone_physics_pick_entity == Some(entity_id) {
            return 0.0;
        }
        // Preview de animación corriendo: sin aura de selección sobre esta
        // entidad para ver la animación limpia (vuelve sola al parar/fin).
        if self.entity_animation_play_state(entity_id).0 {
            return 0.0;
        }
        if is_selected {
            1.0
        } else if is_hovered {
            2.0
        } else {
            0.0
        }
    }

    /// Graba y presenta un frame entero (host standalone).
    pub fn render(&mut self) -> Result<(), SurfacePresentError> {
        let frame = {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("engine3d/begin_frame");
            let _timing = crate::engine3d::frame_timing::Span::new(
                crate::engine3d::frame_timing::Stage::GpuWait,
            );
            match self.vulkan.begin_frame() {
                Ok(frame) => frame,
                Err(FrameAcquire::Outdated) => return Err(Reconfigure),
                Err(FrameAcquire::Skip) => {
                    #[cfg(feature = "profiling")]
                    puffin::profile_scope!("engine3d/frame_skipped");
                    return Err(SkipFrame);
                }
                Err(FrameAcquire::Fail(error)) => {
                    log::error!(
                        "no se pudo adquirir el frame: {}",
                        first_line(&error.message)
                    );
                    return Err(Validation);
                }
            }
        };
        self.render_into(&frame)?;
        self.finish_present(&frame);
        self.vulkan
            .submit_and_present(&frame)
            .map_err(|error| match error {
                FrameAcquire::Outdated | FrameAcquire::Skip => Reconfigure,
                FrameAcquire::Fail(error) => {
                    log::error!(
                        "no se pudo presentar el frame: {}",
                        first_line(&error.message)
                    );
                    Validation
                }
            })
    }

    /// Reparte el frustum en cascadas y calcula la matriz luz·proyección de cada capa.
    ///
    /// La base de cámara sale de la matriz de vista —válida tanto en órbita de editor como en
    /// FPS—: sus filas son right/up/backward en espacio mundo, y `forward = -backward`. El up de
    /// la luz es el que fija el cardinal del amanecer, no el de la cámara.
    pub(super) fn build_shadow_cascades(&self, aspect: f32) -> CascadeFrame {
        let tier = self.shadow_tier;
        let count = tier.cascade_count().min(MAX_SHADOW_CASCADES);
        // Con Off no se dibuja nada, pero se calcula una cascada de relleno para que el array
        // contenga matrices finitas y `light_view_proj` siga siendo válido.
        let drawn = count.max(1);
        let map_size = self.active_shadow_map_size().max(1);
        let view = self.camera_view_matrix().to_cols_array_2d();
        let row = |index: usize| {
            GlamVec3::new(view[0][index], view[1][index], view[2][index]).normalize_or_zero()
        };
        let (right_cam, up_cam, backward) = (row(0), row(1), row(2));
        let (forward, right, up) = if backward == GlamVec3::ZERO
            || right_cam == GlamVec3::ZERO
            || up_cam == GlamVec3::ZERO
        {
            // Vista degenerada (ojo justo sobre el blanco): cámara canónica hacia -Z.
            (GlamVec3::NEG_Z, GlamVec3::X, GlamVec3::Y)
        } else {
            (-backward, right_cam, up_cam)
        };

        let near = self.camera.near.max(0.05);
        // Alcance = radio de bounds × escala del tier (x1.45 solo en Ultra), acotado al far
        // de la cámara: detrás de ahí no hay nada que sombrear.
        let radius = self.world_bounds_3d.radius().max(24.0);
        let far_limit = self.camera.far.max(near + 2.0);
        let shadow_far = (radius * tier.shadow_distance_scale()).clamp(near + 2.0, far_limit);
        let tan_half_fov_y = (self.camera.fov_y * 0.5).tan().max(1e-4);
        let eye = self.camera_world_position();
        let light_up = light_up_for_cardinal(self.sun_rise_cardinal);

        let camera = CascadeCamera {
            eye,
            forward,
            right,
            up,
            tan_half_fov_y,
            aspect: aspect.max(0.01),
            near,
            shadow_far,
        };
        let set = cascade_set(
            &camera,
            drawn,
            map_size,
            self.directional_light_dir,
            light_up,
        );
        let mut out = CascadeFrame {
            camera,
            matrices: set.matrices,
            splits: set.splits,
            extents: set.extents,
            params: [0.0; 4],
            count,
        };
        // Ninguna loncha encajó (sol degenerado / bounds inválidos): se mantiene la matriz
        // matriz sobre los bounds en vez de dejar identidades que proyectarían basura.
        if out.extents.iter().all(|extent| *extent == 0.0) {
            let fallback = self.build_light_view_proj();
            let fallback_extent = self.light_shadow_extent_m();
            out.matrices.fill(fallback);
            out.extents.fill(fallback_extent);
        }
        out.params = [
            tier.cascade_soft_radius(),
            tier.cascade_fade(),
            1.0 / map_size as f32,
            count as f32,
        ];
        out
    }

    /// Transita la imagen del swapchain a `PRESENT_SRC_KHR` tras grabar la escena.
    ///
    /// En ventana única el editor no la llama: graba egui encima y transita al final.
    pub fn finish_present(&self, frame: &FrameTarget) {
        if let Some(renderer) = self.frame_renderer.as_ref() {
            renderer.finish_present(frame);
        }
    }
}
