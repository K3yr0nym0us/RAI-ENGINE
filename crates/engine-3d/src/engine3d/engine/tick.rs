use std::time::Instant;

use crate::engine3d::ecs::Transform;
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::{AUTOSAVE_INTERVAL, ActiveAnimation, AnimationState, State};

impl State {
    pub fn update_entity_facing_from_horizontal(&mut self, entity_id: u32, horizontal: f32) {
        const EPS: f32 = 0.0001;
        if horizontal.abs() <= EPS {
            return;
        }
        self.entity_facing_right.insert(entity_id, horizontal > 0.0);
    }

    pub fn resolve_animation_flip(&self, entity_id: u32, anim: &AnimationState) -> bool {
        let facing_right = self
            .entity_facing_right
            .get(&entity_id)
            .copied()
            .unwrap_or(true);
        let target_is_left = !facing_right;
        anim.flip_horizontal ^ target_is_left
    }

    pub fn start_animation_deferred(&mut self, entity_id: u32, name: String) {
        let anim_opt = self
            .animations
            .get(&entity_id)
            .and_then(|m| m.get(&name))
            .cloned();
        let Some(anim) = anim_opt else {
            return;
        };

        self.active_animations.remove(&entity_id);

        if let Some(t) = self.world.get::<Transform>(entity_id).cloned() {
            self.anim_saved_transforms
                .entry(entity_id)
                .and_modify(|saved| {
                    saved.0 = t.position;
                })
                .or_insert((t.position, t.scale));
        }

        if let Some(ref audio_decoded) = anim.audio_decoded {
            let audio = std::sync::Arc::clone(audio_decoded);
            match self.world.get::<Transform>(entity_id) {
                Some(transform) => {
                    self.play_audio_at_internal(audio, anim.loop_, transform.position)
                }
                None => self.play_audio_internal(audio, anim.loop_),
            }
        }

        self.script_engine.detach_animation_scripts(entity_id);
        for script in &anim.scripts {
            let anim_path = format!("$anim$::{}", script.id);
            let _ = self
                .script_engine
                .attach_script(entity_id, &anim_path, &script.source);
        }

        self.active_animations.insert(
            entity_id,
            ActiveAnimation {
                animation_id: name,
                current_frame: 0,
                last_frame_time: Instant::now(),
                fps: anim.fps,
                finished: false,
            },
        );
    }

    pub fn show_first_frame_of_animation(&mut self, entity_id: u32, animation_id: &str) {
        let frame_data = self
            .animations
            .get(&entity_id)
            .and_then(|m| m.get(animation_id))
            .and_then(|anim| {
                anim.frames.first().map(|first| {
                    let flip = self.resolve_animation_flip(entity_id, anim);
                    let (px, py) = first.resolved_pivot(anim.logical_w, anim.logical_h);
                    (
                        first.path.clone(),
                        px,
                        py,
                        anim.logical_w,
                        anim.logical_h,
                        first
                            .src_x
                            .zip(first.src_y)
                            .zip(first.src_w.zip(first.src_h))
                            .map(|((x, y), (w, h))| (x, y, w, h)),
                        flip,
                    )
                })
            });

        if let Some((path, pivot_x, pivot_y, logical_w, logical_h, src_rect, flip_horizontal)) =
            frame_data
        {
            self.play_animation_frame(
                entity_id,
                &path,
                pivot_x,
                pivot_y,
                logical_w,
                logical_h,
                src_rect,
                flip_horizontal,
            );
        }
    }

    /// Notifica al `State` qué eje del gizmo está siendo arrastrado.
    pub fn set_active_gizmo_axis(&mut self, axis: Option<usize>) {
        self.active_gizmo_axis = axis;
    }

    /// Compatibilidad IPC 2D: en 3D el hint Ctrl no se dibuja (solo HUD vía `screen_hud_image`).
    pub fn set_snap_hint_visible(&mut self, _visible: bool) {}

    /// AABB mundial de la selección: centro + semiejes (misma fuente para gizmo y rotación).
    pub fn selection_world_bounds(&self) -> Option<(glam::Vec3, glam::Vec3)> {
        let ids = self.selected_entity_ids();
        if ids.is_empty() {
            return None;
        }

        let mut bounds_min = glam::Vec3::splat(f32::INFINITY);
        let mut bounds_max = glam::Vec3::splat(f32::NEG_INFINITY);
        for id in ids {
            let t = self.world.get::<crate::engine3d::ecs::Transform>(id)?;
            let (center, half) = self.entity_world_pick_aabb(id, t);
            bounds_min = bounds_min.min(center - half);
            bounds_max = bounds_max.max(center + half);
        }
        if !bounds_min.is_finite() || !bounds_max.is_finite() {
            return None;
        }
        let half = (bounds_max - bounds_min) * 0.5;
        let center = (bounds_max + bounds_min) * 0.5;
        Some((center, half))
    }

    /// Centro de selección para gizmo/grupo (centro del AABB mundial de la malla).
    pub fn selection_center(&self) -> Option<glam::Vec3> {
        self.selection_world_bounds().map(|(center, _)| center)
    }

    /// Mayor dimensión (m) del AABB de selección para acotar el gizmo en objetos pequeños.
    pub fn selection_max_extent(&self) -> Option<f32> {
        let ids: Vec<u32> = if !self.selected_entities.is_empty() {
            self.selected_entities.clone()
        } else {
            self.selected_entity.into_iter().collect()
        };
        if ids.is_empty() {
            return None;
        }
        let mut max_extent = 0.0f32;
        for id in ids {
            let t = self.world.get::<Transform>(id)?;
            let (_, half) = self.entity_world_pick_aabb(id, t);
            let extent = half[0].max(half[1]).max(half[2]) * 2.0;
            max_extent = max_extent.max(extent);
        }
        Some(max_extent.max(1e-4))
    }

    /// Semiejes del AABB mundial de la selección (eje X/Y/Z alineados al mundo).
    pub fn selection_world_half_extents(&self) -> Option<glam::Vec3> {
        self.selection_world_bounds().map(|(_, half)| half)
    }

    /// Inicio de cada flecha del gizmo en unidades del mesh (antes de escalar).
    pub fn transform_gizmo_axis_start_mesh(&self) -> Option<[f32; 3]> {
        let half = self.selection_world_half_extents()?;
        let scale = self.transform_gizmo_world_scale()?;
        let anchor = self.selection_center()?;
        let gap_world = rai_engine_core::gizmo::axis_gap_world(
            self.camera_world_position(),
            anchor,
            self.camera.fov_y,
            self.size.height,
        );
        Some([
            rai_engine_core::gizmo::axis_start_mesh_units(half.x, gap_world, scale),
            rai_engine_core::gizmo::axis_start_mesh_units(half.y, gap_world, scale),
            rai_engine_core::gizmo::axis_start_mesh_units(half.z, gap_world, scale),
        ])
    }

    /// Escala del gizmo de transformación (pantalla + tope por tamaño de selección).
    pub fn transform_gizmo_world_scale(&self) -> Option<f32> {
        let anchor = self.selection_center()?;
        let screen = rai_engine_core::gizmo::world_scale_perspective(
            self.camera_world_position(),
            anchor,
            self.camera.fov_y,
            self.size.height,
        );
        Some(rai_engine_core::gizmo::clamp_scale_for_selection(
            screen,
            self.selection_max_extent(),
        ))
    }

    /// Escala del gizmo de rotación: al menos un poco más grande que el AABB de la selección.
    pub fn transform_gizmo_rotation_world_scale(&self) -> Option<f32> {
        let base = self.transform_gizmo_world_scale()?;
        let half = self.selection_world_half_extents()?;
        let anchor = self.selection_center()?;
        let gap_world = rai_engine_core::gizmo::axis_gap_world(
            self.camera_world_position(),
            anchor,
            self.camera.fov_y,
            self.size.height,
        );
        const MARGIN: f32 = 1.18;
        let min_radius_world = half.x.max(half.y).max(half.z) + gap_world;
        let min_scale = min_radius_world / crate::engine3d::gizmo::GIZMO_ROTATION_RING_RADIUS;
        Some(base.max(min_scale * MARGIN))
    }

    /// Métricas instantáneas para el overlay del editor (fps, frame time, draws,
    /// bodies, GPU%, agua B9). CPU se deja en el evento 1 Hz: muestrearlo cada frame es caro.
    /// El agua viaja como `WaterStats` y solo cuando hay celdas activas
    /// (`cells > 0`); en caso contrario es `None`.
    pub fn live_frame_metrics(&self) -> crate::engine3d::host::LiveFrameMetrics {
        let water = self.water.stats();
        let water = (water.cells > 0).then_some(water);
        (
            self.live_fps,
            self.delta_time * 1000.0,
            self.last_draw_calls,
            self.physics.body_count(),
            self.process_metrics_sampler.sample_gpu_percent(),
            water,
        )
    }

    pub fn update(&mut self) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/tick");
        let now = Instant::now();
        self.delta_time = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        // FPS suavizados en caliente: el overlay del editor los lee cada frame,
        // sin depender del evento `debug_metrics` que se emite 1 vez por segundo.
        let instant_fps = 1.0 / self.delta_time.max(1e-4);
        self.live_fps = if self.live_fps <= 0.0 {
            instant_fps
        } else {
            self.live_fps * 0.9 + instant_fps * 0.1
        };
        // Plugin worldgen: avanza la cola de chunks con presupuesto por frame.
        self.worldgen_tick();
        self.advance_scene_stream();
        // Cubo de líquidos: autómata celular a 5 Hz (independiente de worldgen).
        self.water_tick(self.delta_time);
        // Ciclo día/noche: el sol orbita la esfera del cielo (o sigue la fase manual).
        // Mientras se arrastra el gizmo del sol se suspende el avance automático.
        let sun_dragged = self
            .selected_entity
            .or_else(|| self.selected_entities.last().copied())
            == self.sun_entity
            && self.active_gizmo_axis.is_some();
        if !sun_dragged {
            self.tick_sun_cycle(self.delta_time);
        }

        self.metrics_frame_count += 1;
        if now.duration_since(self.metrics_last_emit) >= std::time::Duration::from_secs(1) {
            let elapsed_secs = now.duration_since(self.metrics_last_emit).as_secs_f32();
            let fps = self.metrics_frame_count as f32 / elapsed_secs;
            let physics_bodies = self.physics.body_count();
            let (play_character_position, play_character_yaw, play_character_pitch) =
                if self.play_character_entity.is_some() {
                    let pose = self.play_camera_pose();
                    (
                        Some(self.play_character_feet_position().to_array()),
                        Some(pose.yaw),
                        Some(pose.pitch),
                    )
                } else {
                    (None, None, None)
                };
            send_event(&EngineEvent::DebugMetrics {
                fps,
                frame_time_ms: self.delta_time * 1000.0,
                draw_calls: self.last_draw_calls,
                physics_bodies,
                cpu_percent: self.process_metrics_sampler.sample_cpu_percent(),
                gpu_percent: self.process_metrics_sampler.sample_gpu_percent(),
                play_character_position,
                play_character_yaw,
                play_character_pitch,
                sun_cycle_phase: Some(self.sun_cycle_phase),
            });
            self.metrics_last_emit = now;
            self.metrics_frame_count = 0;
            self.warn_invalid_transforms();
        }
        if self.autosave_enabled
            && !self.scene_stream_active()
            && now.duration_since(self.autosave_last_tick) >= AUTOSAVE_INTERVAL
        {
            send_event(&EngineEvent::AutosaveTick);
            self.autosave_last_tick = now;
        }
        if !self.preview_playing
            && now.duration_since(self.merge_backup_last_sweep)
                >= crate::engine3d::merge::backup::MERGE_BACKUP_SWEEP_INTERVAL
        {
            self.merge_backup_last_sweep = now;
            self.prune_expired_merge_backups();
        }
        self.update_scripts();
        self.apply_plane_tool_held_rotation();
        // Terraforming: held-button sculpting at a constant rate.
        self.terraform_tick();
        self.sculpt_tick();
        self.update_scene_scripts();
        self.poll_billboard_reuploads();
        if self.preview_playing {
            let skip_sync = self
                .play_character_entity
                .map(|id| vec![id])
                .unwrap_or_default();
            self.physics
                .step(self.delta_time, &mut self.world, &skip_sync);
            self.update_execution_areas_3d();
            self.sync_script_attachments();
            self.follow_player_with_editor_camera();
        }
        self.tick_projectiles(self.delta_time);
        self.tick_npc_ai(self.delta_time);
        self.update_footsteps();
        self.box_shape_rotate_tick();
        // Interacción (prompt anclado + callback on_interact) tras el step de física.
        self.update_play_interaction();
        self.script_pressed_keys.clear();
        self.apply_level_requests();
    }

    /// Avisa una sola vez por entidad si la física dejó su transform en NaN/Inf.
    fn warn_invalid_transforms(&mut self) {
        let ids = self.world.entities().to_vec();
        for id in ids {
            let Some(transform) = self.world.get::<Transform>(id) else {
                self.invalid_transform_warned.remove(&id);
                continue;
            };
            let bad = if !transform.position.is_finite() {
                Some("posición")
            } else if !transform.rotation.is_finite() {
                Some("rotación")
            } else if !transform.scale.is_finite() {
                Some("escala")
            } else {
                None
            };
            match bad {
                Some(part) => {
                    if self.invalid_transform_warned.insert(id) {
                        log::warn!(
                            target: "physics_transform",
                            "transform no finito en la entidad {id} ({part})"
                        );
                    }
                }
                None => {
                    self.invalid_transform_warned.remove(&id);
                }
            }
        }
    }
}
