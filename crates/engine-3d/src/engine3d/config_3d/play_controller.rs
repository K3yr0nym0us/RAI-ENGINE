use std::collections::HashSet;

use glam::Vec3;

use crate::engine3d::config_3d::character_anchor::{
    PLAY_CHARACTER_GROUND_PROBE, PLAY_CHARACTER_JUMP_SPEED, PLAY_CHARACTER_KEYBOARD_SPEED,
    PLAY_CHARACTER_SPRINT_MULTIPLIER,
};
use crate::engine3d::ecs::Transform;
use crate::engine3d::engine::State;

impl State {
    pub fn clear_play_controller_script_frame(&mut self) {
        self.play_controller_script_input.clear();
        self.play_controller_script_walk_speed = None;
        self.play_controller_script_sprint_multiplier = None;
        self.play_controller_script_jump_speed = None;
    }

    pub fn uses_scripted_play_controller(&self) -> bool {
        let Some(player_id) = self.play_character_entity else {
            return false;
        };
        let Some(bindings) = self.control_bindings_by_entity.get(&player_id) else {
            return false;
        };
        bindings
            .keyboard_mouse
            .values()
            .any(|s| !s.source.trim().is_empty())
            || bindings
                .gamepad
                .values()
                .any(|s| !s.source.trim().is_empty())
    }

    pub fn play_controller_effective_inputs(
        &self,
        hardware_pressed: &HashSet<String>,
    ) -> HashSet<String> {
        if self.uses_scripted_play_controller() {
            self.play_controller_script_input.clone()
        } else {
            hardware_pressed.clone()
        }
    }

    fn play_controller_jump_speed(&self) -> f32 {
        self.play_controller_script_jump_speed
            .unwrap_or(PLAY_CHARACTER_JUMP_SPEED)
    }

    pub fn is_play_controller_active(&self) -> bool {
        self.preview_playing
    }

    fn play_controller_move_speed(&self, pressed_inputs: &HashSet<String>) -> f32 {
        let mut speed = self
            .play_controller_script_walk_speed
            .unwrap_or(PLAY_CHARACTER_KEYBOARD_SPEED);
        if pressed_inputs.contains("SHIFT") {
            let sprint = self
                .play_controller_script_sprint_multiplier
                .unwrap_or(PLAY_CHARACTER_SPRINT_MULTIPLIER);
            speed *= sprint;
        }
        speed
    }

    pub fn reset_play_controller_motion(&mut self) {
        self.play_controller_velocity = Vec3::ZERO;
        self.play_controller_on_floor = false;
        self.play_controller_jump_queued = false;
        self.play_controller_jump_request_active = false;
        self.play_controller_jump_request_prev = false;
    }

    /// Solicita salto. NO aplica velocidad aquí (eso lo decide `apply_play_controller_keyboard`).
    pub fn queue_play_controller_jump(&mut self) {
        if !self.is_play_controller_active() {
            return;
        }
        self.play_controller_jump_request_active = true;
    }

    pub fn apply_play_controller_keyboard(
        &mut self,
        pressed_inputs: &HashSet<String>,
        delta_time: f32,
    ) {
        if !self.is_play_controller_active() || delta_time <= 0.0 {
            return;
        }

        let Some((radius, half_height, _, _)) = self.play_character_capsule_for_controller() else {
            return;
        };
        let up = Vec3::Y;
        let exclude = self.play_character_movement_excluded_colliders();

        let dt = delta_time.min(0.05);
        let move_speed = self.play_controller_move_speed(pressed_inputs);
        let mut feet = self.play_character_feet_position();
        let old_feet = feet;
        let mut velocity = self.play_controller_velocity;

        // Root motion: el hueso raíz del clip activo mueve y gira al jugador.
        // Se aplica ANTES del shape cast para no atravesar geometría.
        let root_motion = self.root_motion_delta_for_player(dt);
        if let Some((_, root_rotation)) = root_motion
            && let Some(player_id) = self.play_character_entity
            && let Some(t) = self.world.get_mut::<Transform>(player_id)
        {
            t.rotation = (t.rotation * root_rotation).normalize();
        }

        let jump_held_now =
            self.play_controller_jump_request_active || pressed_inputs.contains("SPACE");
        let jump_just_pressed = jump_held_now && !self.play_controller_jump_request_prev;
        self.play_controller_jump_request_prev = jump_held_now;
        self.play_controller_jump_request_active = false;

        let mut on_floor = self.play_controller_on_floor;
        let gravity = self.physics.gravity_magnitude();

        if jump_just_pressed && on_floor {
            velocity.y = self.play_controller_jump_speed();
            on_floor = false;
        }

        if !on_floor {
            velocity.y -= gravity * dt;
        } else if velocity.y < 0.0 {
            velocity.y = 0.0;
        }

        let (sy, cy) = self.camera.yaw.sin_cos();
        let forward = Vec3::new(-cy, 0.0, -sy).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();

        let mut wish = Vec3::ZERO;
        if pressed_inputs.contains("W") {
            wish += forward;
        }
        if pressed_inputs.contains("S") {
            wish -= forward;
        }
        if pressed_inputs.contains("D") {
            wish += right;
        }
        if pressed_inputs.contains("A") {
            wish -= right;
        }

        if wish.length_squared() > f32::EPSILON {
            wish = wish.normalize() * move_speed;
        }
        velocity.x = wish.x;
        velocity.z = wish.z;

        if let Some((delta, _)) = root_motion {
            velocity.x += delta.x / dt;
            velocity.y += delta.y / dt;
            velocity.z += delta.z / dt;
        }

        let (new_feet, slide_on_floor) = self.physics.move_character_capsule_at_feet(
            feet,
            up,
            velocity,
            dt,
            radius,
            half_height,
            PLAY_CHARACTER_GROUND_PROBE,
            &exclude,
        );
        feet = new_feet;
        on_floor = slide_on_floor;

        if on_floor && velocity.y < 0.0 {
            velocity.y = 0.0;
        }

        self.set_play_character_feet_position(feet);
        self.sync_play_camera_on_player_feet_moved(old_feet, feet);
        self.play_controller_velocity = velocity;
        self.play_controller_on_floor = on_floor;
        self.play_controller_jump_queued = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
    use crate::engine3d::config_3d::world_bounds::WorldBounds3D;
    use crate::engine3d::ecs::World;

    /// Sin clamp XZ ni ningún cuerpo de entidad (escena solo-jugador): el
    /// shape-cast del controlador debe parar la cápsula en los muros laterales
    /// (radio antes de la cara) en los 4 lados y una esquina, a sprint con el
    /// dt máximo del controlador (0.05 s), y apoyarla en el suelo al caer.
    /// Cada iteración replica la cadencia del runtime: `step` (en `update`)
    /// sincroniza la broad-phase antes del movimiento del controlador.
    #[test]
    fn sprinting_capsule_stays_inside_world_walls() {
        let bounds = WorldBounds3D::new_square(20.0);
        let mut physics = PhysicsWorld::new();
        physics.rebuild_world_bounds_colliders(&bounds);
        let mut ecs = World::new();

        let radius = 0.35;
        let half_height = PhysicsWorld::capsule_half_height_from_scale(1.7, radius);
        let speed = PLAY_CHARACTER_KEYBOARD_SPEED * PLAY_CHARACTER_SPRINT_MULTIPLIER;
        let dt = 0.05;

        let dirs = [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(1.0, 0.0, 1.0).normalize_or_zero(),
        ];
        for dir in dirs {
            let mut feet = Vec3::new(-dir.x * 8.0, 0.05, -dir.z * 8.0);
            for _ in 0..60 {
                physics.step(dt, &mut ecs, &[]);
                feet = physics
                    .move_character_capsule_at_feet(
                        feet,
                        Vec3::Y,
                        dir * speed,
                        dt,
                        radius,
                        half_height,
                        PLAY_CHARACTER_GROUND_PROBE,
                        &[],
                    )
                    .0;
            }
            assert!(
                feet.x >= bounds.min_x() + radius - 0.01
                    && feet.x <= bounds.max_x() - radius + 0.01
                    && feet.z >= bounds.min_z() + radius - 0.01
                    && feet.z <= bounds.max_z() - radius + 0.01,
                "la cápsula salió del mundo hacia {dir}: pies={feet}"
            );
        }

        let mut feet = Vec3::new(0.0, 2.0, 0.0);
        for _ in 0..60 {
            physics.step(dt, &mut ecs, &[]);
            feet = physics
                .move_character_capsule_at_feet(
                    feet,
                    Vec3::Y,
                    Vec3::new(0.0, -5.0, 0.0),
                    dt,
                    radius,
                    half_height,
                    PLAY_CHARACTER_GROUND_PROBE,
                    &[],
                )
                .0;
        }
        assert!(
            feet.y >= bounds.min_y() - 0.01 && feet.y <= 0.05,
            "la cápsula no quedó apoyada en el suelo: pies={feet}"
        );
    }
}
