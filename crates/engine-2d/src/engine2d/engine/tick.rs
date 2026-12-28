use std::time::Instant;

use crate::engine2d::ecs::Transform;
use crate::engine2d::ipc::{EngineEvent, send_event};

use super::State;
use super::types::AUTOSAVE_INTERVAL;

impl State {
    /// Métricas instantáneas para el overlay del editor (fps, frame time, draws,
    /// bodies, GPU%). CPU se deja en el evento 1 Hz: muestrearlo cada frame es caro.
    pub fn live_frame_metrics(&self) -> (f32, f32, u32, u32, Option<f32>) {
        (
            self.live_fps,
            self.delta_time * 1000.0,
            self.last_draw_calls,
            self.physics_2d.body_count(),
            self.process_metrics_sampler.sample_gpu_percent(),
        )
    }

    pub fn update(&mut self) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine2d/tick");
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

        // Emitir métricas de debug ~1 vez por segundo.
        self.metrics_frame_count += 1;
        if now.duration_since(self.metrics_last_emit) >= std::time::Duration::from_secs(1) {
            let elapsed_secs = now.duration_since(self.metrics_last_emit).as_secs_f32();
            let fps = self.metrics_frame_count as f32 / elapsed_secs;
            let physics_bodies = self.physics_2d.body_count();
            send_event(&EngineEvent::DebugMetrics {
                fps,
                frame_time_ms: self.delta_time * 1000.0,
                draw_calls: self.last_draw_calls,
                physics_bodies,
                cpu_percent: self.process_metrics_sampler.sample_cpu_percent(),
                gpu_percent: self.process_metrics_sampler.sample_gpu_percent(),
            });
            self.metrics_last_emit = now;
            self.metrics_frame_count = 0;
            self.warn_invalid_transforms();
        }
        if self.autosave_enabled && now.duration_since(self.autosave_last_tick) >= AUTOSAVE_INTERVAL
        {
            send_event(&EngineEvent::AutosaveTick);
            self.autosave_last_tick = now;
        }
        if std::mem::take(&mut self.game_menu.restart_requested) {
            self.restart_play_level();
        }
        self.update_scripts();
        self.update_scene_scripts();
        self.script_pressed_keys.clear();
        self.tick_projectiles(self.delta_time);
        if self.preview_playing && self.camera_2d.is_some() {
            // Los deslizamientos pendientes (on_press slide) se avanzan antes del paso
            // de física para que la velocidad esté lista cuando Rapier integra el cuerpo.
            self.advance_pending_slides();
            self.physics_2d.step(self.delta_time, &mut self.world);
            // Sincronizar anim_saved_transforms con la posición post-physics (ya bloqueada
            // por colisiones) para que update_animations() no restaure la posición original.
            self.sync_physics_anim_origins();
            self.update_execution_areas_2d();
        }
        // Animaciones HUD (entrada/salida) en play: el overlay es una malla
        // reconstruida, así que se avanza la máquina de estados y se
        // recompone por frame mientras haya animación (o en el frame final).
        let now = std::time::Instant::now();
        let dt = now
            .duration_since(self.player_ui_anim_last_tick)
            .as_secs_f32();
        self.player_ui_anim_last_tick = now;
        let was_animating = self.player_ui_has_active_animation();
        let was_previewing = self.player_ui_edit_preview.is_some();
        let animating = self.advance_player_ui_animations(dt);
        let preview_animating = self.advance_player_ui_edit_preview(dt);
        if self.player_ui_hud_visible()
            && (was_animating || animating || was_previewing || preview_animating)
        {
            self.rebuild_player_ui_overlay_live();
        }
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

    /// Sincroniza anim_saved_transforms desde la posición actual del Transform
    /// para entidades que tienen física activa y están en medio de una animación.
    /// Necesario para que move_physics_entity funcione con animaciones de pivot.
    fn sync_physics_anim_origins(&mut self) {
        let ids: Vec<u32> = self.anim_saved_transforms.keys().copied().collect();
        for id in ids {
            if self.physics_2d.has_physics(id)
                && self.physics_2d.get_body_type(id) != "static"
                && let Some(t) = self.world.get::<Transform>(id)
            {
                let (px, py) = (t.position.x, t.position.y);
                if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
                    saved.0.x = px;
                    saved.0.y = py;
                }
            }
        }
    }

    /// Avanza los deslizamientos pendientes (`engine.move_entity_slide`) frame a frame.
    /// Debe llamarse ANTES del paso de física para que la velocidad esté lista cuando
    /// Rapier integra el cuerpo. Respeta colisiones usando el shape-cast kinematic.
    fn advance_pending_slides(&mut self) {
        let dt = self.delta_time;
        let ids: Vec<u32> = self.pending_slides.keys().copied().collect();
        for id in ids {
            let Some(slide) = self.pending_slides.get(&id).copied() else {
                continue;
            };
            let (cx, cy) = if let Some(t) = self.world.get::<Transform>(id) {
                (t.position.x, t.position.y)
            } else {
                self.pending_slides.remove(&id);
                continue;
            };
            let delta_x = slide.target_x - cx;
            let delta_y = if slide.keep_current_y {
                0.0
            } else {
                slide.target_y - cy
            };
            let dist = (delta_x * delta_x + delta_y * delta_y).sqrt();
            if dist <= 0.02 {
                self.pending_slides.remove(&id);
                continue;
            }
            // Limitar velocidad para no sobrepasar el destino en el último frame.
            let max_speed = dist / dt.max(0.001);
            let effective_speed = slide.speed.min(max_speed);
            let dir_x = delta_x / dist;
            let dir_y = delta_y / dist;
            let moved = self
                .physics_2d
                .move_physics_entity(id, effective_speed, dir_x, dir_y, dt);
            if !moved {
                // Fallback: traslación directa para entidades sin física activa.
                let step_x = dir_x * effective_speed * dt;
                let step_y = dir_y * effective_speed * dt;
                if let Some(t) = self.world.get_mut::<Transform>(id) {
                    t.position.x += step_x;
                    t.position.y += step_y;
                }
            }
        }
    }
}
