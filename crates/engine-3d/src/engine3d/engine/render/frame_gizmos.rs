use super::*;

impl State {
    pub(super) fn prepare_frame_gizmos(
        &mut self,
        probe_list: &[(crate::engine3d::ecs::EntityId, GlamVec3, usize)],
        aspect: f32,
    ) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("prepare_frame_gizmos");
        if self.debug_mode && !self.preview_playing {
            let key =
                crate::engine3d::config_3d::collision_overlay::editor_collision_overlay_key(self);
            if self.collision_overlay_buffer.content_hash != key {
                let verts =
                    crate::engine3d::config_3d::collision_overlay::editor_collision_overlay_verts(
                        self,
                    );
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.collision_overlay_buffer,
                    &verts,
                );
                self.collision_overlay_buffer.content_hash = key;
            }
        }

        if !self.preview_playing || self.debug_mode {
            crate::engine3d::gizmo::refresh_lines(
                &self.vulkan,
                &mut self.probe_gizmo_buffer,
                probe_gizmo_key(probe_list),
                || build_probe_gizmo_verts(probe_list),
            );
        }

        // Gizmo de cámara FP en modo editor: cubito en el ojo + frustum hasta el
        // rectángulo lejano, para visualizar a dónde mirará la cámara al pulsar Play.
        if !self.preview_playing
            && !self.player_ui_edit_active
            && self.has_play_character()
            && let Some((eye, yaw, pitch)) = self.play_character_camera_gizmo_pose()
        {
            let fov_y = self.camera.fov_y;
            let distance = self.fps_editor_frustum_distance;
            let key = fps_frustum_key(eye, yaw, pitch, fov_y, aspect, distance);
            if self.fps_frustum_buffer.content_hash != key {
                let verts = crate::engine3d::gizmo::fps_camera_frustum_verts(
                    eye, yaw, pitch, fov_y, aspect, distance,
                );
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.fps_frustum_buffer,
                    &verts,
                );
                self.fps_frustum_buffer.content_hash = key;
            }
        }

        // Agent inspection cameras: one distinguishable frustum per agent so
        // the user sees where each assistant is looking while editing, without
        // touching the editor or player camera.
        if !self.preview_playing && !self.player_ui_edit_active && !self.agent_cameras.is_empty() {
            let cameras = self.agent_cameras.entries();
            let mut key = crate::engine3d::gizmo::overlay_hash();
            crate::engine3d::gizmo::mix_u64(&mut key, cameras.len() as u64);
            crate::engine3d::gizmo::mix_f32(&mut key, aspect);
            for (_, camera, color_index) in &cameras {
                let (yaw, pitch) = camera.yaw_pitch();
                crate::engine3d::gizmo::mix_u64(&mut key, *color_index as u64);
                crate::engine3d::gizmo::mix_vec3(&mut key, camera.eye.to_array());
                crate::engine3d::gizmo::mix_f32(&mut key, yaw);
                crate::engine3d::gizmo::mix_f32(&mut key, pitch);
                crate::engine3d::gizmo::mix_f32(&mut key, camera.fov_y);
                crate::engine3d::gizmo::mix_f32(&mut key, camera.gizmo_distance());
            }
            if self.agent_camera_frustum_buffer.content_hash != key {
                let mut verts = Vec::new();
                for (_, camera, color_index) in &cameras {
                    let (yaw, pitch) = camera.yaw_pitch();
                    verts.extend(crate::engine3d::gizmo::camera_frustum_verts(
                        camera.eye,
                        yaw,
                        pitch,
                        camera.fov_y,
                        aspect,
                        camera.gizmo_distance(),
                        crate::engine3d::config_3d::agent_camera::agent_camera_color(*color_index),
                    ));
                }
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.agent_camera_frustum_buffer,
                    &verts,
                );
                self.agent_camera_frustum_buffer.content_hash = key;
            }
        }

        if !self.preview_playing && !self.player_ui_edit_active {
            let key =
                crate::engine3d::config_3d::skeleton_debug::selected_skeleton_overlay_key(self);
            if self.skeleton_overlay_buffer.content_hash != key {
                let verts =
                    crate::engine3d::config_3d::skeleton_debug::selected_skeleton_overlay_verts(
                        self,
                    );
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.skeleton_overlay_buffer,
                    &verts,
                );
                self.skeleton_overlay_buffer.content_hash = key;
            }
            let key = crate::engine3d::config_3d::socket_debug::selected_socket_overlay_key(self);
            if self.socket_overlay_buffer.content_hash != key {
                let verts =
                    crate::engine3d::config_3d::socket_debug::selected_socket_overlay_verts(self);
                crate::engine3d::gizmo::write_lines(
                    &self.vulkan,
                    &mut self.socket_overlay_buffer,
                    &verts,
                );
                self.socket_overlay_buffer.content_hash = key;
            }
        }

        // Círculos de los emisores (siempre en edición y en play con debug;
        // sin círculo en play normal) y disco de hover del sol: relleno
        // translúcido azul, igual que el resaltado de modelos 3D.
        if (!self.preview_playing || self.debug_mode) && !self.player_ui_edit_active {
            let key = self.hover_highlight_overlay_key();
            if self.emitter_hover_overlay.content_hash != key {
                let verts = self.hover_highlight_overlay_verts();
                crate::engine3d::gizmo::write_triangles(
                    &self.vulkan,
                    &mut self.emitter_hover_overlay,
                    &verts,
                );
                self.emitter_hover_overlay.content_hash = key;
            }
        }
    }
}
