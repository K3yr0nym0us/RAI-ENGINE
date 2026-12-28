use std::collections::HashSet;

use glam::Vec3;
use rai_engine_core::scripting::script_declares_movement;

use crate::engine3d::config_3d::character_anchor::{
    PLAY_CHARACTER_CROUCH_HEIGHT_SCALE, PLAY_CHARACTER_CROUCH_SPEED, PLAY_CHARACTER_GROUND_PROBE,
    PLAY_CHARACTER_JUMP_SPEED, PLAY_CHARACTER_KEYBOARD_SPEED, PLAY_CHARACTER_SPRINT_MULTIPLIER,
};
use crate::engine3d::ecs::Transform;
use crate::engine3d::engine::State;
use crate::engine3d::scripting::ScriptCmd;

/// What the player is asked to do in one controller step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveIntent {
    pub forward: f32,
    pub right: f32,
    pub sprint: bool,
    pub crouch: bool,
}

impl MoveIntent {
    /// Adds what the key names mean to what the scripts asked for by name.
    #[must_use]
    pub fn with_keys(mut self, keys: &HashSet<String>) -> Self {
        let axis = |positive: &str, negative: &str| {
            f32::from(i8::from(keys.contains(positive)) - i8::from(keys.contains(negative)))
        };
        self.forward += axis("W", "S");
        self.right += axis("D", "A");
        self.sprint |= keys.contains("SHIFT");
        self.crouch |= keys.contains("CTRL");
        self
    }

    /// Records a movement call of a script. `false` for any other command.
    pub fn absorb(&mut self, command: &ScriptCmd) -> bool {
        match *command {
            ScriptCmd::PlayControllerMove { forward, right } => {
                self.forward += forward;
                self.right += right;
            }
            ScriptCmd::PlayControllerSprint => self.sprint = true,
            ScriptCmd::PlayControllerCrouch => self.crouch = true,
            _ => return false,
        }
        true
    }

    /// Walk direction, of length 1 at most: diagonals and two bindings at
    /// once are not faster; shorter values walk slower.
    #[must_use]
    pub fn direction(&self, forward: Vec3, right: Vec3) -> Vec3 {
        (forward * self.forward + right * self.right).clamp_length_max(1.0)
    }
}

/// Scripts written before `fp_move` and friends only tune speeds: for them the
/// name of the bound key is still the action of the play character.
#[must_use]
pub fn binding_key_fallback<'a>(control_key: &'a str, source: &str) -> Option<&'a str> {
    (!script_declares_movement(source)).then_some(control_key)
}

impl State {
    pub fn clear_play_controller_script_frame(&mut self) {
        self.play_controller_script_input.clear();
        self.play_controller_script_intent = MoveIntent::default();
        self.play_controller_script_walk_speed = None;
        self.play_controller_script_sprint_multiplier = None;
        self.play_controller_script_jump_speed = None;
        self.play_controller_script_crouch_speed = None;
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

    fn play_controller_move_speed(&self, sprinting: bool, crouching: bool) -> f32 {
        if crouching {
            return self
                .play_controller_script_crouch_speed
                .unwrap_or(PLAY_CHARACTER_CROUCH_SPEED);
        }
        let mut speed = self
            .play_controller_script_walk_speed
            .unwrap_or(PLAY_CHARACTER_KEYBOARD_SPEED);
        if sprinting {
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
        self.set_play_crouch_drop(0.0);
        self.play_character_motion = Default::default();
        self.animation_arbiter.clear();
    }

    /// Lowers or raises the play camera with the crouch.
    fn set_play_crouch_drop(&mut self, drop: f32) {
        let delta = drop - self.play_crouch_drop;
        if delta == 0.0 {
            return;
        }
        self.play_crouch_drop = drop;
        // The saved first-person eye must keep following in all views.
        // (Fixed-tracking has its own camera position and is not affected.)
        match self.play_camera_follow_mode {
            crate::engine3d::ipc::PlayCameraFollowMode::MoveWithCharacter => {
                self.play_camera_eye_position.y -= delta;
            }
            crate::engine3d::ipc::PlayCameraFollowMode::FollowCharacter => {
                self.apply_follow_character_camera_snap();
            }
        }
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

        let intent = self.play_controller_script_intent.with_keys(pressed_inputs);
        let mut on_floor = self.play_controller_on_floor;
        // Crouching shrinks the capsule; standing back up needs headroom.
        let standing = 2.0 * (half_height + radius);
        let crouched_half =
            (standing * PLAY_CHARACTER_CROUCH_HEIGHT_SCALE * 0.5 - radius).max(0.01);
        let rise = standing - 2.0 * (crouched_half + radius);
        let swimming = self
            .water
            .surface_at(feet.x, feet.z)
            .is_some_and(|(level, floor)| {
                feet.y >= floor - 0.5 && level - feet.y >= standing * FLOAT_DEPTH * 0.8
            });
        let was_crouching = self.play_character_motion.crouching;
        let crouching = !swimming
            && (intent.crouch
                || (was_crouching
                    && !self.physics.capsule_can_rise(
                        feet,
                        radius,
                        crouched_half,
                        rise,
                        &exclude,
                    )));
        let capsule_half = if crouching {
            crouched_half
        } else {
            half_height
        };
        let move_speed = self.play_controller_move_speed(intent.sprint, crouching);
        let gravity = self.physics.gravity_magnitude();

        if jump_just_pressed && on_floor && !crouching {
            velocity.y = self.play_controller_jump_speed();
            on_floor = false;
        }

        if !on_floor {
            velocity.y -= gravity * dt;
        } else if velocity.y < 0.0 {
            velocity.y = 0.0;
        }

        let swim = self
            .water
            .surface_at(feet.x, feet.z)
            .and_then(|(level, floor)| {
                let input = SwimInput {
                    up: jump_held_now,
                    down: intent.crouch || pressed_inputs.contains("C"),
                    jump_speed: self.play_controller_jump_speed(),
                };
                let height = 2.0 * (half_height + radius);
                (feet.y >= floor - 0.5).then(|| swim_motion(feet.y, height, level, &input))?
            });
        if let Some(swim) = swim {
            // Water drags the vertical speed towards the swim speed.
            let previous = self.play_controller_velocity.y;
            velocity.y = match swim.vertical {
                Some(target) => previous + (target - previous) * (dt * 6.0).min(1.0),
                None => velocity.y,
            };
        }

        let fixed_angle = self.play_camera_view.is_fixed_angle();
        let (forward, right) = if fixed_angle {
            self.play_screen_move_basis()
        } else {
            let (sy, cy) = self.camera.yaw.sin_cos();
            let forward = Vec3::new(-cy, 0.0, -sy).normalize_or_zero();
            let right = forward.cross(Vec3::Y).normalize_or_zero();
            (forward, right)
        };

        let mut wish = intent.direction(forward, right);

        let mut facing_wish = wish;
        if wish.length_squared() > f32::EPSILON {
            wish *= move_speed;
            facing_wish = wish;
        }

        // Fixed-angle views: the character turns to face where it walks.
        if fixed_angle
            && facing_wish.length_squared() > f32::EPSILON
            && let Some(player_id) = self.play_character_entity
            && let Some(t) = self.world.get_mut::<Transform>(player_id)
        {
            let dir = facing_wish.normalize();
            let yaw_for_look = (-dir.z).atan2(-dir.x);
            let target_yaw =
                crate::engine3d::config_3d::fps_camera::mesh_yaw_from_camera_and_forward(
                    yaw_for_look,
                    self.play_character_mesh_forward_xz,
                );
            let (cur_y, _, _) = t.rotation.to_euler(glam::EulerRot::YXZ);
            let mut delta = target_yaw - cur_y;
            while delta > std::f32::consts::PI {
                delta -= std::f32::consts::TAU;
            }
            while delta < -std::f32::consts::PI {
                delta += std::f32::consts::TAU;
            }
            let turn = (dt * 12.0).min(1.0);
            let new_yaw = cur_y + delta * turn;
            t.rotation = glam::Quat::from_rotation_y(new_yaw);
        }
        let drag = swim.map_or(1.0, |s| s.speed);
        velocity.x = wish.x * drag;
        velocity.z = wish.z * drag;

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
            capsule_half,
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

        let blend = (dt * 12.0).min(1.0);
        let target = if crouching { rise } else { 0.0 };
        let mut drop = self.play_crouch_drop + (target - self.play_crouch_drop) * blend;
        if (drop - target).abs() < 0.005 {
            drop = target;
        }
        self.set_play_crouch_drop(drop);

        let motion = &mut self.play_character_motion;
        motion.crouching = crouching;
        motion.moving = wish.length_squared() > f32::EPSILON;
        motion.moving_back = !fixed_angle && intent.forward < 0.0;
        motion.on_floor = on_floor;
        motion.rising = !on_floor && velocity.y > 0.0;
        if on_floor {
            if motion.air_time > 0.0 {
                motion.last_air_time = motion.air_time;
                motion.air_time = 0.0;
                motion.ground_time = 0.0;
            }
            motion.ground_time += dt;
        } else {
            motion.air_time += dt;
            motion.ground_time = 0.0;
        }
    }
}

/// Water deeper than this share of the player floats them.
const FLOAT_DEPTH: f32 = 0.75;

pub(crate) struct SwimInput {
    pub up: bool,
    pub down: bool,
    pub jump_speed: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Swim {
    /// Horizontal speed multiplier.
    pub speed: f32,
    /// Vertical speed to approach; `None` = only wading, gravity rules.
    pub vertical: Option<f32>,
}

/// Swimming and buoyancy of a capsule standing at `feet_y`. `None` = dry.
pub(crate) fn swim_motion(feet_y: f32, height: f32, level: f32, input: &SwimInput) -> Option<Swim> {
    let depth = level - feet_y;
    if depth <= 0.0 {
        return None;
    }
    let float = height * FLOAT_DEPTH;
    if depth < float * 0.8 {
        let speed = 1.0 - 0.4 * (depth / float);
        return Some(Swim {
            speed,
            vertical: None,
        });
    }
    let vertical = if input.down {
        -2.0
    } else if input.up {
        // Near the surface the swim up becomes a hop out of the water.
        if depth < float * 1.1 {
            input.jump_speed
        } else {
            2.5
        }
    } else {
        ((depth - float) * 2.0).clamp(-1.0, 1.5)
    };
    Some(Swim {
        speed: 0.6,
        vertical: Some(vertical),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swimming_floats_dives_and_wades() {
        let input = |up, down| SwimInput {
            up,
            down,
            jump_speed: 5.0,
        };
        assert!(swim_motion(1.0, 1.8, 0.5, &input(false, false)).is_none());
        let wading = swim_motion(0.0, 1.8, 0.4, &input(false, false)).unwrap();
        assert!(wading.vertical.is_none() && wading.speed < 1.0);
        let deep = |i| swim_motion(0.0, 1.8, 5.0, &i).unwrap().vertical.unwrap();
        assert!(deep(input(false, false)) > 0.0, "buoyancy");
        assert!(deep(input(false, true)) < 0.0, "dive");
        assert_eq!(deep(input(true, false)), 2.5);
        let surface = swim_motion(0.0, 1.8, 1.4, &input(true, false)).unwrap();
        assert_eq!(surface.vertical, Some(5.0));
    }
    use rai_engine_core::editor_defaults::controls::default_play_character_control_bindings;
    use rai_engine_core::scripting::{ScriptEngine, ScriptEngineProfile};

    /// One held frame of a binding, the way the engine turns it into movement.
    fn held(key: &str, source: &str) -> MoveIntent {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let commands = engine
            .run_control_script_while_held(1, key, "test", source, None)
            .unwrap();
        let mut intent = MoveIntent::default();
        for command in &commands {
            intent.absorb(command);
        }
        let keys = binding_key_fallback(key, source)
            .map(str::to_string)
            .into_iter()
            .collect();
        intent.with_keys(&keys)
    }

    #[test]
    fn default_scripts_act_the_same_on_any_key_or_button() {
        let bindings = default_play_character_control_bindings().keyboard_mouse;
        for (original, moved) in [
            ("W", "I"),
            ("S", "W"),
            ("A", "D-UP"),
            ("D", "A"),
            ("SHIFT", "MOUSE_MIDDLE"),
            ("CTRL", "B"),
            ("E", "S"),
            ("MOUSE_RIGHT", "D"),
        ] {
            let source = &bindings[original].source;
            assert_eq!(held(moved, source), held(original, source), "{original}");
        }
        let walk = held("I", &bindings["W"].source);
        let direction = walk.direction(Vec3::NEG_Z, Vec3::X);
        assert_eq!(direction, Vec3::NEG_Z, "W script on I walks forward");
    }

    #[test]
    fn scripts_that_only_tune_speeds_still_use_the_key_name() {
        let old = "// engine.fp_move(1, 0);\nengine.fp_set_walk_speed(4);";
        assert_eq!(held("W", old).forward, 1.0);
        assert_eq!(held("A", old).right, -1.0);
        assert!(held("SHIFT", old).sprint);
        assert!(held("CTRL", old).crouch);
        assert_eq!(held("I", old), MoveIntent::default());
    }

    #[test]
    fn fp_move_is_clamped_and_takes_whole_or_decimal_numbers() {
        let fast = held("I", "engine.fp_move(5, 1.0);");
        assert_eq!((fast.forward, fast.right), (1.0, 1.0));
        assert!((fast.direction(Vec3::NEG_Z, Vec3::X).length() - 1.0).abs() < 1e-6);
        let slow = held("I", "engine.fp_move(0.5, 0);");
        assert_eq!(slow.direction(Vec3::NEG_Z, Vec3::X).length(), 0.5);
    }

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
