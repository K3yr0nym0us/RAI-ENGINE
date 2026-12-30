use glam::Vec3;

use crate::engine3d::config_3d::character_anchor::{
    PLAY_CHARACTER_EDITOR_ORBIT_DISTANCE, PLAY_CHARACTER_EYE_OFFSET, PLAY_CHARACTER_MOUSE_SPEED,
};
use crate::engine3d::ecs::Transform;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

/// Forward de la c?mara proyectado al plano XZ. Coincide con `Camera::view_forward` con pitch=0.
fn look_xz_from_camera_yaw(camera_yaw: f32) -> glam::Vec2 {
    let (sy, cy) = camera_yaw.sin_cos();
    glam::Vec2::new(-cy, -sy)
}

/// Yaw del mesh para que su forward local apunte hacia donde mira la c?mara (offset 0).
pub fn mesh_yaw_from_camera_and_forward(camera_yaw: f32, mesh_forward_xz: glam::Vec2) -> f32 {
    let look = look_xz_from_camera_yaw(camera_yaw);
    mesh_forward_xz.y.atan2(mesh_forward_xz.x) - look.y.atan2(look.x)
}

impl State {
    /// Editor 3D (sin play activo): el viewport usa `editor_orbit_target` + `editor_viewport_*`.
    pub fn uses_editor_viewport_camera(&self) -> bool {
        !self.is_play_controller_active()
    }

    /// Jugador FP en editor: el transform del mesh no mueve el viewport.
    pub fn editor_orbit_decoupled_from_player(&self) -> bool {
        self.uses_editor_viewport_camera() && self.has_play_character()
    }

    pub fn viewport_orbit_angles(&self) -> (f32, f32, f32) {
        if self.uses_editor_viewport_camera() {
            (
                self.editor_viewport_yaw,
                self.editor_viewport_pitch,
                self.editor_viewport_distance,
            )
        } else {
            (self.camera.yaw, self.camera.pitch, self.camera.distance)
        }
    }

    /// Copia la vista orbital actual a los campos del editor (al cargar / salir de play).
    /// Fija el blanco orbital del editor (una vez al crear el jugador o al orbitar manualmente).
    pub fn init_editor_viewport_for_player(&mut self, body_center: Vec3) {
        if !self.uses_editor_viewport_camera() {
            return;
        }
        self.editor_orbit_target = body_center;
        self.editor_viewport_yaw = self.camera.yaw;
        self.editor_viewport_pitch = self.camera.pitch;
        if self.editor_viewport_distance < 0.5 {
            self.editor_viewport_distance = PLAY_CHARACTER_EDITOR_ORBIT_DISTANCE;
        }
        // Posici?n inicial del ojo de la c?mara FPS: en el ojo del Player. Una vez aqu?,
        // el ojo es independiente: mover al Player en editor no la altera.
        self.play_camera_eye_position =
            self.play_character_feet_position() + self.play_character_eye_world_offset();
        self.capture_play_camera_follow_offset();
        self.ensure_editor_camera_entity();
        self.sync_editor_camera_entity_from_viewport();
    }

    /// Punto al que mira la ?rbita del editor (pivote de `look_at`, no la posici?n del ojo).
    pub fn editor_orbit_look_at_pivot(&self) -> Vec3 {
        if let Some(id) = self.editor_camera_entity {
            if let Some(t) = self.world.get::<Transform>(id) {
                t.position
            } else {
                self.editor_orbit_target
            }
        } else {
            self.editor_orbit_target
        }
    }

    /// Punto al que mira la c?mara orbital del viewport.
    pub fn orbit_view_anchor(&self) -> Vec3 {
        if self.uses_editor_viewport_camera() {
            return self.editor_orbit_look_at_pivot();
        }
        self.camera.target
    }

    pub fn pan_editor_viewport(&mut self, dx: f32, dy: f32) {
        let offset = self.camera.pan_offset_with_distance(
            self.editor_orbit_target,
            dx,
            dy,
            self.editor_viewport_distance,
            self.editor_viewport_yaw,
            self.editor_viewport_pitch,
        );
        self.editor_orbit_target += offset;
        self.sync_editor_camera_entity_from_viewport();
    }

    pub fn orbit_editor_viewport(&mut self, dx: f32, dy: f32) {
        const SENSITIVITY: f32 = 0.005;
        self.editor_viewport_yaw += dx * SENSITIVITY;
        self.editor_viewport_pitch = (self.editor_viewport_pitch - dy * SENSITIVITY).clamp(
            -std::f32::consts::FRAC_PI_2 + 0.05,
            std::f32::consts::FRAC_PI_2 - 0.05,
        );
        self.sync_editor_camera_entity_from_viewport();
    }

    pub fn zoom_editor_viewport(&mut self, delta: f32) {
        self.editor_viewport_distance =
            (self.editor_viewport_distance - delta * 0.3).clamp(0.5, 500.0);
        self.sync_editor_camera_entity_from_viewport();
    }

    pub fn camera_view_matrix(&self) -> glam::Mat4 {
        if let Some(camera) = self.snapshot_camera {
            return camera.view_matrix();
        }
        if self.uses_player_fps_viewport() {
            return self.play_camera_pose().view_matrix();
        }
        let anchor = self.orbit_view_anchor();
        let (yaw, pitch, dist) = self.viewport_orbit_angles();
        self.camera.view_matrix_at_angles(anchor, yaw, pitch, dist)
    }

    pub fn camera_world_position(&self) -> Vec3 {
        if let Some(camera) = self.snapshot_camera {
            return camera.eye;
        }
        if self.uses_player_fps_viewport() {
            return self.play_camera_pose().eye;
        }
        let anchor = self.orbit_view_anchor();
        let (yaw, pitch, dist) = self.viewport_orbit_angles();
        self.camera.position_at_angles(anchor, yaw, pitch, dist)
    }

    pub fn camera_proj_matrix(&self, aspect: f32) -> glam::Mat4 {
        if let Some(camera) = self.snapshot_camera {
            return camera.proj_matrix(aspect, self.camera.near, self.camera.far);
        }
        self.camera.proj_matrix(aspect)
    }

    pub fn camera_to_uniform_at_anchor(
        &self,
        anchor: Vec3,
        aspect: f32,
    ) -> crate::engine3d::config_3d::camera_3d::CameraUniform {
        if let Some(camera) = self.snapshot_camera {
            let view = camera.view_matrix();
            return crate::engine3d::config_3d::camera_3d::CameraUniform {
                view_proj: (camera.proj_matrix(aspect, self.camera.near, self.camera.far) * view)
                    .to_cols_array_2d(),
            };
        }
        let view = if self.uses_player_fps_viewport() {
            self.play_camera_pose().view_matrix()
        } else {
            let (yaw, pitch, dist) = self.viewport_orbit_angles();
            self.camera.view_matrix_at_angles(anchor, yaw, pitch, dist)
        };
        crate::engine3d::config_3d::camera_3d::CameraUniform {
            view_proj: (self.camera.proj_matrix(aspect) * view).to_cols_array_2d(),
        }
    }

    /// Pose visual de la cámara de juego para dibujar el gizmo de frustum en el editor.
    /// Usa la vista activa (first/third/top-down...) como única fuente de verdad.
    pub fn play_character_camera_gizmo_pose(&self) -> Option<(Vec3, f32, f32)> {
        let _ = self.play_character_entity?;
        let pose = self.play_camera_pose();
        Some((pose.eye, pose.yaw, pose.pitch))
    }

    /// Eye offset SIEMPRE en world Y (cámara FPS anclada al pivote del jugador).
    pub fn play_character_eye_world_offset(&self) -> Vec3 {
        Vec3::new(0.0, PLAY_CHARACTER_EYE_OFFSET, 0.0)
    }

    /// Centra la ?rbita del editor en la selecci?n (jugador incluido).
    pub fn sync_editor_camera_focus(&mut self) {
        if self.is_play_controller_active() {
            return;
        }

        if let Some(center) = self.selection_center() {
            if self.uses_editor_viewport_camera() {
                self.editor_orbit_target = center;
                self.ensure_editor_camera_entity();
                self.sync_editor_camera_entity_from_viewport();
                self.camera.orbit_pivot_offset = Vec3::ZERO;
            } else {
                let focus_player = self
                    .selected_entity
                    .and_then(|id| self.play_character_entity.map(|p| p == id))
                    .unwrap_or(false);
                if focus_player {
                    self.camera.target = self.play_character_feet_position();
                    self.camera.orbit_pivot_offset = Vec3::new(0.0, PLAY_CHARACTER_EYE_OFFSET, 0.0);
                } else {
                    self.camera.target = center;
                    self.camera.orbit_pivot_offset = Vec3::ZERO;
                }
            }
        } else if self.has_play_character() && !self.editor_orbit_decoupled_from_player() {
            self.camera.target = self.play_character_feet_position();
            self.camera.orbit_pivot_offset = Vec3::new(0.0, PLAY_CHARACTER_EYE_OFFSET, 0.0);
        } else {
            self.camera.orbit_pivot_offset = Vec3::ZERO;
        }
    }

    pub fn sync_fps_camera_mode(&mut self) {
        if self.is_play_controller_active() {
            // Play: sin c?mara de ojos del player; render desde acorde?n C?mara.
            self.camera.orbit_pivot_offset = Vec3::ZERO;
            self.camera.eye_height_offset = 0.0;
            self.camera.eye_offset_local = Vec3::ZERO;
        } else if self.has_play_character() {
            self.camera.eye_height_offset = 0.0;
            self.camera.eye_offset_local = Vec3::ZERO;
            if self.editor_viewport_distance < 0.5 {
                self.editor_viewport_distance = PLAY_CHARACTER_EDITOR_ORBIT_DISTANCE;
                self.camera.distance = self.editor_viewport_distance;
            }
            self.sync_editor_camera_focus();
        } else {
            self.camera.orbit_pivot_offset = Vec3::ZERO;
            self.camera.eye_height_offset = 0.0;
            self.camera.eye_offset_local = Vec3::ZERO;
        }
    }

    /// Vista guardada: `yaw`/`pitch` = viewport orbital; `fps_camera_*` = cono FPS (`camera.*`).
    /// En editor el cuerpo no se gira con la ?rbita; `body_rotation` llega aparte en la carga.
    pub fn apply_play_character_saved_view(
        &mut self,
        position: [f32; 3],
        yaw: f32,
        pitch: f32,
        sync_editor_viewport: bool,
        fps_camera_yaw: Option<f32>,
        fps_camera_pitch: Option<f32>,
        preserve_saved_fps_eye: bool,
    ) {
        self.set_play_character_feet_position(Vec3::from_array(position));
        let pitch_clamped = pitch.clamp(
            -std::f32::consts::FRAC_PI_2 + 0.05,
            std::f32::consts::FRAC_PI_2 - 0.05,
        );
        let cam_yaw = fps_camera_yaw.unwrap_or(yaw);
        let cam_pitch = fps_camera_pitch.unwrap_or(pitch).clamp(
            -std::f32::consts::FRAC_PI_2 + 0.05,
            std::f32::consts::FRAC_PI_2 - 0.05,
        );
        self.camera.yaw = cam_yaw;
        self.camera.pitch = cam_pitch;
        if sync_editor_viewport && self.uses_editor_viewport_camera() {
            let feet = Vec3::from_array(position);
            let half_h = self.play_character_body_height_world(1.0) * 0.5;
            self.editor_orbit_target = feet + glam::Vec3::new(0.0, half_h, 0.0);
            self.editor_viewport_yaw = yaw;
            self.editor_viewport_pitch = pitch_clamped;
            if !preserve_saved_fps_eye {
                self.play_camera_eye_position =
                    self.play_character_feet_position() + self.play_character_eye_world_offset();
            }
            self.ensure_editor_camera_entity();
            self.sync_editor_camera_entity_from_viewport();
        }
        // En editor: NO girar el mesh del jugador al editar la camara (entidades desacopladas).
        // En play: el mouse-look usa `apply_fps_mouse_look` que si alinea cuerpo y camara.
        if self.is_play_controller_active() {
            self.sync_player_rotation_from_look();
        }
        self.sync_fps_camera_mode();

        self.play_controller_velocity = Vec3::ZERO;
        self.play_controller_on_floor = false;
        self.clamp_play_character_camera_to_bounds();
    }

    pub fn play_character_head_world(&self) -> Vec3 {
        self.play_character_feet_position() + self.play_character_eye_world_offset()
            - Vec3::Y * self.play_crouch_drop
    }

    pub fn play_character_body_yaw(&self) -> f32 {
        let Some(id) = self.play_character_entity else {
            return 0.0;
        };
        let Some(t) = self.world.get::<Transform>(id) else {
            return 0.0;
        };
        t.rotation.to_euler(glam::EulerRot::YXZ).0
    }

    pub(crate) fn follow_offset_world_from_local(local: Vec3, body_yaw: f32) -> Vec3 {
        let (sy, cy) = body_yaw.sin_cos();
        Vec3::new(
            local.x * cy - local.z * sy,
            local.y,
            local.x * sy + local.z * cy,
        )
    }

    fn follow_offset_local_from_world(world: Vec3, body_yaw: f32) -> Vec3 {
        let (sy, cy) = body_yaw.sin_cos();
        Vec3::new(
            world.x * cy + world.z * sy,
            world.y,
            -world.x * sy + world.z * cy,
        )
    }

    pub fn capture_play_camera_follow_offset(&mut self) {
        if !self.has_play_character() {
            return;
        }
        let head = self.play_character_head_world();
        let world = self.play_camera_eye_position - head;
        self.play_camera_follow_offset = world;
        self.play_camera_follow_offset_local =
            Self::follow_offset_local_from_world(world, self.play_character_body_yaw());
    }

    pub(crate) fn resolve_play_camera_eye_line_of_sight(
        &self,
        focus: Vec3,
        desired_eye: Vec3,
    ) -> Vec3 {
        let offset = desired_eye - focus;
        let dist = offset.length();
        if dist < 1e-4 {
            return desired_eye;
        }
        let exclude = self.play_character_movement_excluded_colliders();
        const MARGIN: f32 = 0.12;
        if let Some(hit_dist) = self
            .physics
            .raycast_first_hit_distance(focus, offset, dist, &exclude)
        {
            let t = (hit_dist - MARGIN).max(0.0);
            return focus + offset.normalize() * t;
        }
        desired_eye
    }

    pub fn apply_follow_character_camera_snap(&mut self) {
        let head = self.play_character_head_world();
        let world_offset = Self::follow_offset_world_from_local(
            self.play_camera_follow_offset_local,
            self.play_character_body_yaw(),
        );
        let desired = head + world_offset;
        self.play_camera_eye_position = self.resolve_play_camera_eye_line_of_sight(head, desired);
        self.play_camera_follow_offset = self.play_camera_eye_position - head;
    }

    pub fn sync_play_camera_on_player_feet_moved(&mut self, old_feet: Vec3, new_feet: Vec3) {
        let delta = new_feet - old_feet;
        if delta.length_squared() < 1e-10 {
            return;
        }
        // The saved first-person eye must keep following in all views so switching
        // back to first person restores correctly. (Fixed-tracking uses its own
        // camera position and is not affected.)
        match self.play_camera_follow_mode {
            crate::engine3d::ipc::PlayCameraFollowMode::MoveWithCharacter => {
                self.play_camera_eye_position += delta;
            }
            crate::engine3d::ipc::PlayCameraFollowMode::FollowCharacter => {
                self.apply_follow_character_camera_snap();
            }
        }
    }

    pub fn set_play_camera_follow_mode(
        &mut self,
        mode: crate::engine3d::ipc::PlayCameraFollowMode,
    ) {
        if self.play_camera_follow_mode == mode {
            return;
        }
        self.play_camera_follow_mode = mode;
        // Only first person uses the saved eye as the active camera.
        if self.play_camera_view.is_first_person() {
            self.capture_play_camera_follow_offset();
            if mode == crate::engine3d::ipc::PlayCameraFollowMode::FollowCharacter {
                self.apply_follow_character_camera_snap();
            }
        }
        log::info!(
            "[cámara] modo de seguimiento: {}",
            match mode {
                crate::engine3d::ipc::PlayCameraFollowMode::FollowCharacter => "seguir personaje",
                crate::engine3d::ipc::PlayCameraFollowMode::MoveWithCharacter =>
                    "moverse junto al personaje",
            }
        );
    }

    pub fn set_play_camera_view(&mut self, view: crate::engine3d::ipc::PlayCameraView) {
        if self.play_camera_view == view {
            return;
        }
        self.play_camera_view = view;
        if view == crate::engine3d::ipc::PlayCameraView::FixedTracking
            && self.play_camera_fixed_position.is_none()
        {
            // Initialise from the current saved eye when fixed_tracking is first selected.
            self.play_camera_fixed_position = Some(self.play_camera_eye_position);
        }
        // Switching views never overwrites play_camera_eye_position, saved yaw/pitch,
        // or follow offset. First-person restores them as-is.
        if view.is_first_person() {
            self.capture_play_camera_follow_offset();
            if self.play_camera_follow_mode
                == crate::engine3d::ipc::PlayCameraFollowMode::FollowCharacter
            {
                self.apply_follow_character_camera_snap();
            }
        }
        log::info!("[cámara] vista de juego: {:?}", view);
    }

    /// Aplica cambios parciales de la cámara de juego en editor (sin tocar al Player).
    pub fn apply_play_camera_view_patch(
        &mut self,
        position_axis: Option<crate::engine3d::ipc::AxisValue>,
        yaw: Option<f32>,
        pitch: Option<f32>,
        fov_y: Option<f32>,
        frustum_distance: Option<f32>,
        camera_follow_mode: Option<crate::engine3d::ipc::PlayCameraFollowMode>,
        camera_view: Option<crate::engine3d::ipc::PlayCameraView>,
        camera_clip_radius: Option<f32>,
        camera_filters: Option<rai_engine_core::camera_filters::CameraFilters>,
    ) {
        if let Some(view) = camera_view {
            self.set_play_camera_view(view);
        }
        if let Some(av) = position_axis {
            if self.play_camera_view == crate::engine3d::ipc::PlayCameraView::FixedTracking {
                let mut eye = self
                    .play_camera_fixed_position
                    .unwrap_or(self.play_camera_eye_position);
                match av.axis {
                    0 => eye.x = av.value,
                    1 => eye.y = av.value,
                    2 => eye.z = av.value,
                    _ => {}
                }
                // Fixed-tracking owns this position; never move the saved first-person eye.
                self.play_camera_fixed_position = Some(eye);
            } else {
                let mut eye = self.play_camera_eye_position;
                match av.axis {
                    0 => eye.x = av.value,
                    1 => eye.y = av.value,
                    2 => eye.z = av.value,
                    _ => {}
                }
                self.play_camera_eye_position = eye;
                self.capture_play_camera_follow_offset();
            }
        }
        if let Some(mode) = camera_follow_mode {
            self.set_play_camera_follow_mode(mode);
        }
        if let Some(y) = yaw {
            self.camera.yaw = y;
        }
        if let Some(p) = pitch {
            self.camera.pitch = p.clamp(
                -std::f32::consts::FRAC_PI_2 + 0.05,
                std::f32::consts::FRAC_PI_2 - 0.05,
            );
        }
        if let Some(fov) = fov_y {
            self.camera.fov_y = fov.clamp(0.1, std::f32::consts::FRAC_PI_2 - 0.01);
        }
        if let Some(dist) = frustum_distance {
            self.fps_editor_frustum_distance = dist.clamp(0.5, 50.0);
        }
        if let Some(radius) = camera_clip_radius {
            self.play_camera_clip_radius = radius.clamp(0.0, 1.0);
        }
        if let Some(filters) = camera_filters {
            self.camera_filters = filters.sanitized();
        }
        self.emit_play_character_view_changed(false);
    }

    /// Fija los filtros de cámara del runtime (Rhai) sin tocar el guardado.
    pub fn set_camera_filters_runtime(
        &mut self,
        filters: rai_engine_core::camera_filters::CameraFilters,
    ) {
        self.camera_filters = filters.sanitized();
        self.emit_play_character_view_changed(false);
    }

    /// Aplica vista (pies + cámara + opcional FOV/frustum/cuerpo) y notifica al frontend.
    pub fn apply_play_character_view(
        &mut self,
        position: [f32; 3],
        yaw: f32,
        pitch: f32,
        fov_y: Option<f32>,
        frustum_distance: Option<f32>,
        camera_follow_mode: Option<crate::engine3d::ipc::PlayCameraFollowMode>,
        camera_view: Option<crate::engine3d::ipc::PlayCameraView>,
        body_rotation: Option<[f32; 4]>,
        body_scale: Option<[f32; 3]>,
        camera_eye_position: Option<[f32; 3]>,
        fps_camera_yaw: Option<f32>,
        fps_camera_pitch: Option<f32>,
    ) {
        let preserve_eye = camera_eye_position.is_some();
        self.apply_play_character_saved_view(
            position,
            yaw,
            pitch,
            true,
            fps_camera_yaw,
            fps_camera_pitch,
            preserve_eye,
        );
        if let (Some(id), Some(rot), Some(scale)) =
            (self.play_character_entity, body_rotation, body_scale)
        {
            let rot_q = glam::Quat::from_xyzw(rot[0], rot[1], rot[2], rot[3]);
            self.apply_play_character_transform_editor(
                id,
                None,
                Some(rot_q),
                Some(glam::Vec3::from_array(scale)),
            );
        } else if let (Some(id), Some(rot)) = (self.play_character_entity, body_rotation) {
            let rot_q = glam::Quat::from_xyzw(rot[0], rot[1], rot[2], rot[3]);
            self.apply_play_character_transform_editor(id, None, Some(rot_q), None);
        } else if let (Some(id), Some(scale)) = (self.play_character_entity, body_scale) {
            self.apply_play_character_transform_editor(
                id,
                None,
                None,
                Some(glam::Vec3::from_array(scale)),
            );
        }
        if let Some(fov) = fov_y {
            self.camera.fov_y = fov.clamp(0.1, std::f32::consts::FRAC_PI_2 - 0.01);
        }
        if let Some(dist) = frustum_distance {
            self.fps_editor_frustum_distance = dist.clamp(0.5, 50.0);
        }
        if let Some(mode) = camera_follow_mode {
            self.set_play_camera_follow_mode(mode);
        } else {
            self.capture_play_camera_follow_offset();
        }
        if let Some(view) = camera_view {
            self.set_play_camera_view(view);
        }
        if let Some(eye) = camera_eye_position {
            self.play_camera_eye_position = Vec3::from_array(eye);
            self.capture_play_camera_follow_offset();
        }
        self.emit_play_character_view_changed(true);
    }

    /// Emite la vista actual para que el editor no tenga que derivar poses.
    pub fn emit_play_character_view_changed(&self, sync_editor_viewport: bool) {
        if !self.has_play_character() {
            return;
        }
        let player_id = self.play_character_entity;
        let Some(id) = player_id else {
            return;
        };
        let feet = self.play_character_feet_position();
        let feet_arr = feet.to_array();
        let (body_center, body_rotation, body_scale) =
            if let Some(t) = self.world.get::<Transform>(id) {
                (
                    feet_arr,
                    [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                    t.scale.to_array(),
                )
            } else {
                return;
            };
        let (yaw, pitch) = if self.uses_editor_viewport_camera() {
            (self.editor_viewport_yaw, self.editor_viewport_pitch)
        } else {
            let pose = self.play_camera_pose();
            (pose.yaw, pose.pitch)
        };
        let editor_orbit_target = self
            .editor_camera_entity
            .map(|_| self.editor_orbit_target.to_array());
        let reported_eye =
            if self.play_camera_view == crate::engine3d::ipc::PlayCameraView::FixedTracking {
                self.play_camera_fixed_position
                    .unwrap_or(self.play_camera_eye_position)
            } else {
                self.play_camera_eye_position
            };
        send_event(&EngineEvent::PlayCharacterViewChanged {
            player_id,
            editor_camera_id: self.editor_camera_entity,
            editor_orbit_target,
            position: feet.to_array(),
            camera_eye_position: reported_eye.to_array(),
            fps_camera_yaw: self.camera.yaw,
            fps_camera_pitch: self.camera.pitch,
            yaw,
            pitch,
            fov_y: self.camera.fov_y,
            frustum_distance: self.fps_editor_frustum_distance,
            camera_clip_radius: self.play_camera_clip_radius,
            camera_follow_mode: self.play_camera_follow_mode,
            camera_view: self.play_camera_view,
            camera_filters: self.camera_filters.sanitized(),
            body_center,
            body_rotation,
            body_scale,
            sync_editor_viewport,
        });
    }

    pub fn apply_fps_mouse_look(&mut self, dx: f32, dy: f32) {
        if !self.is_play_controller_active() {
            return;
        }
        if !self.play_camera_view.uses_mouse_look() {
            return;
        }

        let (scale_x, scale_y) = self.look_scale();
        let yaw_delta = dx * PLAY_CHARACTER_MOUSE_SPEED * scale_x;
        self.camera.yaw += yaw_delta;
        self.camera.pitch = (self.camera.pitch + dy * PLAY_CHARACTER_MOUSE_SPEED * scale_y).clamp(
            -std::f32::consts::FRAC_PI_2 + 0.05,
            std::f32::consts::FRAC_PI_2 - 0.05,
        );
        self.sync_player_rotation_from_look();
    }

    // Excepción retenida: reubica los PIES del jugador tras encoger el mundo o
    // restaurar una vista guardada. Un muro contiene movimiento continuo, no teleports.
    pub fn clamp_play_character_camera_to_bounds(&mut self) {
        let feet = self
            .world_bounds_3d
            .clamp_sphere_center(self.play_character_feet_position(), 0.0);
        self.set_play_character_feet_position(feet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;

    #[test]
    fn eye_offset_is_near_top_of_body() {
        const { assert!(PLAY_CHARACTER_EYE_OFFSET > PLAY_CHARACTER_BODY_HEIGHT * 0.9) };
    }
}
