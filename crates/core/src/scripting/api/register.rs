use rhai::{Dynamic, Engine, INT};

use crate::scripting::script_cmd::ScriptCmd;
use crate::scripting::script_level::register_level_api;
use crate::scripting::script_state::register_state_api;
use crate::scripting::script_world::register_world_api;

use super::context::{ScriptApiContext, ScriptEngineProfile, control_key_move_dir};
use super::entity_api::{register_entity_api, register_input_api};
use super::i18n::register_i18n_api;

macro_rules! register_num_fn1 {
    ($engine:expr, $ctx:expr, $name:expr, |$p:ident| $cmd:expr) => {{
        {
            let c = $ctx.clone();
            $engine.register_fn($name, move |$p: f64| {
                c.clone().push($cmd);
            });
        }
        {
            let c = $ctx.clone();
            $engine.register_fn($name, move |$p: INT| {
                c.clone().push($cmd);
            });
        }
    }};
}

macro_rules! register_id_num2 {
    ($engine:expr, $ctx:expr, $name:expr, |$id:ident, $a:ident, $b:ident| $cmd:expr) => {{
        {
            let c = $ctx.clone();
            $engine.register_fn($name, move |$id: i64, $a: f64, $b: f64| {
                c.clone().push($cmd);
            });
        }
        {
            let c = $ctx.clone();
            $engine.register_fn($name, move |$id: i64, $a: INT, $b: INT| {
                c.clone().push($cmd);
            });
        }
        {
            let c = $ctx.clone();
            $engine.register_fn($name, move |$id: i64, $a: INT, $b: f64| {
                c.clone().push($cmd);
            });
        }
        {
            let c = $ctx.clone();
            $engine.register_fn($name, move |$id: i64, $a: f64, $b: INT| {
                c.clone().push($cmd);
            });
        }
    }};
}

macro_rules! register_id_num3 {
    ($engine:expr, $ctx:expr, $name:expr, |$id:ident, $a:ident, $b:ident, $c:ident| $cmd:expr) => {{
        macro_rules! reg3 {
            ($t1:ty, $t2:ty, $t3:ty) => {{
                let api = $ctx.clone();
                $engine.register_fn($name, move |$id: i64, $a: $t1, $b: $t2, $c: $t3| {
                    api.clone().push($cmd);
                });
            }};
        }
        reg3!(f64, f64, f64);
        reg3!(INT, INT, INT);
        reg3!(INT, INT, f64);
        reg3!(INT, f64, INT);
        reg3!(INT, f64, f64);
        reg3!(f64, INT, INT);
        reg3!(f64, INT, f64);
        reg3!(f64, f64, INT);
    }};
}

macro_rules! register_particle_emitter_fn {
    ($engine:expr, $ctx:expr, $name:expr) => {{
        macro_rules! reg_emit {
            ($t1:ty, $t2:ty, $t3:ty) => {{
                let c = $ctx.clone();
                $engine.register_fn(
                    $name,
                    move |id: i64, material: String, x: $t1, y: $t2, z: $t3| {
                        c.clone().push(ScriptCmd::AddParticleEmitter {
                            id: id as u64,
                            material,
                            position: [x as f32, y as f32, z as f32],
                        });
                    },
                );
            }};
        }
        reg_emit!(f64, f64, f64);
        reg_emit!(INT, INT, INT);
        reg_emit!(INT, INT, f64);
        reg_emit!(INT, f64, INT);
        reg_emit!(INT, f64, f64);
        reg_emit!(f64, INT, INT);
        reg_emit!(f64, INT, f64);
        reg_emit!(f64, f64, INT);
    }};
}

macro_rules! register_num4 {
    ($engine:expr, $ctx:expr, $name:expr, |$a:ident, $b:ident, $c:ident, $d:ident| $cmd:expr) => {{
        macro_rules! reg4 {
            ($t1:ty, $t2:ty, $t3:ty, $t4:ty) => {{
                let api = $ctx.clone();
                $engine.register_fn($name, move |$a: $t1, $b: $t2, $c: $t3, $d: $t4| {
                    api.clone().push($cmd);
                });
            }};
        }
        reg4!(f64, f64, f64, f64);
        reg4!(INT, INT, INT, INT);
        reg4!(INT, f64, f64, f64);
        reg4!(f64, INT, f64, f64);
        reg4!(f64, f64, INT, f64);
        reg4!(f64, f64, f64, INT);
        reg4!(INT, INT, f64, f64);
        reg4!(INT, f64, INT, f64);
        reg4!(INT, f64, f64, INT);
        reg4!(f64, INT, INT, f64);
        reg4!(f64, INT, f64, INT);
        reg4!(f64, f64, INT, INT);
        reg4!(INT, INT, INT, f64);
        reg4!(INT, INT, f64, INT);
        reg4!(INT, f64, INT, INT);
        reg4!(f64, INT, INT, INT);
    }};
}

macro_rules! register_id_num4 {
    ($engine:expr, $ctx:expr, $name:expr, $key:ident, |$a:ident, $b:ident, $c:ident, $d:ident| $cmd:expr) => {{
        macro_rules! reg_id4 {
            ($t1:ty, $t2:ty, $t3:ty, $t4:ty) => {{
                let api = $ctx.clone();
                $engine.register_fn(
                    $name,
                    move |$key: i64, $a: $t1, $b: $t2, $c: $t3, $d: $t4| {
                        api.clone().push($cmd);
                    },
                );
            }};
        }
        reg_id4!(f64, f64, f64, f64);
        reg_id4!(INT, INT, INT, INT);
        reg_id4!(INT, f64, f64, f64);
        reg_id4!(f64, INT, f64, f64);
        reg_id4!(f64, f64, INT, f64);
        reg_id4!(f64, f64, f64, INT);
        reg_id4!(INT, INT, f64, f64);
        reg_id4!(INT, f64, INT, f64);
        reg_id4!(INT, f64, f64, INT);
        reg_id4!(f64, INT, INT, f64);
        reg_id4!(f64, INT, f64, INT);
        reg_id4!(f64, f64, INT, INT);
        reg_id4!(INT, INT, INT, f64);
        reg_id4!(INT, INT, f64, INT);
        reg_id4!(INT, f64, INT, INT);
        reg_id4!(f64, INT, INT, INT);
    }};
}

macro_rules! register_id_text_num4 {
    ($engine:expr, $ctx:expr, $name:expr, $key:ident, $text:ident, |$a:ident, $b:ident, $c:ident, $d:ident| $cmd:expr) => {{
        macro_rules! reg_id_text4 {
            ($t1:ty, $t2:ty, $t3:ty, $t4:ty) => {{
                let api = $ctx.clone();
                $engine.register_fn(
                    $name,
                    move |$key: i64, $text: String, $a: $t1, $b: $t2, $c: $t3, $d: $t4| {
                        api.clone().push($cmd);
                    },
                );
            }};
        }
        reg_id_text4!(f64, f64, f64, f64);
        reg_id_text4!(INT, INT, INT, INT);
        reg_id_text4!(INT, f64, f64, f64);
        reg_id_text4!(f64, INT, f64, f64);
        reg_id_text4!(f64, f64, INT, f64);
        reg_id_text4!(f64, f64, f64, INT);
        reg_id_text4!(INT, INT, f64, f64);
        reg_id_text4!(INT, f64, INT, f64);
        reg_id_text4!(INT, f64, f64, INT);
        reg_id_text4!(f64, INT, INT, f64);
        reg_id_text4!(f64, INT, f64, INT);
        reg_id_text4!(f64, f64, INT, INT);
        reg_id_text4!(INT, INT, INT, f64);
        reg_id_text4!(INT, INT, f64, INT);
        reg_id_text4!(INT, f64, INT, INT);
        reg_id_text4!(f64, INT, INT, INT);
    }};
}

macro_rules! register_projectile_fn {
    ($engine:expr, $ctx:expr, $name:expr) => {{
        macro_rules! reg_projectile {
            ($t1:ty, $t2:ty, $t3:ty) => {{
                let api = $ctx.clone();
                $engine.register_fn(
                    $name,
                    move |template_id: i64, from_id: i64, dir_x: $t1, dir_y: $t2, dir_z: $t3| {
                        api.clone().push(ScriptCmd::FireProjectile {
                            template_id: template_id as u32,
                            from_id: from_id as u32,
                            dir_x: dir_x as f32,
                            dir_y: dir_y as f32,
                            dir_z: dir_z as f32,
                            origin: None,
                        });
                    },
                );
            }};
        }
        reg_projectile!(f64, f64, f64);
        reg_projectile!(INT, INT, INT);
        reg_projectile!(INT, INT, f64);
        reg_projectile!(INT, f64, INT);
        reg_projectile!(INT, f64, f64);
        reg_projectile!(f64, INT, INT);
        reg_projectile!(f64, INT, f64);
        reg_projectile!(f64, f64, INT);
    }};
}

/// Any script number (int or decimal) as f32; non-finite or other values fall
/// back to `fallback`.
fn script_number(value: &Dynamic, fallback: f32) -> f32 {
    value
        .as_float()
        .ok()
        .or_else(|| value.as_int().ok().map(|n| n as f64))
        .filter(|n| n.is_finite())
        .map_or(fallback, |n| n as f32)
}

/// One `fp_move` axis: any script number, clamped to -1..=1; else 0.
fn move_axis(value: &Dynamic) -> f32 {
    let number = value
        .as_float()
        .ok()
        .or_else(|| value.as_int().ok().map(|n| n as f64))
        .filter(|n| n.is_finite())
        .unwrap_or(0.0);
    number.clamp(-1.0, 1.0) as f32
}

fn ui_sound_target(value: &Dynamic) -> String {
    match value.as_int() {
        Ok(id) => format!("button:{id}"),
        Err(_) => format!("screen:{value}"),
    }
}

pub fn register_native_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    register_i18n_api(engine, ctx);
    register_world_api(engine, &ctx.world);
    register_state_api(engine, ctx);

    let c = ctx.clone();
    engine.register_fn("__engine_log", move |msg: String| {
        c.push(ScriptCmd::Log { message: msg });
    });

    let play_input_ctx = ctx.play_input.clone();
    engine.register_fn("__engine_is_play_mode", move || {
        play_input_ctx.lock().map(|g| g.is_play).unwrap_or(false)
    });

    register_id_num2!(engine, ctx, "__engine_move_to", |id, x, y| {
        ScriptCmd::SetPosition {
            id: id as u32,
            x: x as f32,
            y: y as f32,
        }
    });

    register_id_num2!(engine, ctx, "__engine_translate", |id, dx, dy| {
        ScriptCmd::Translate {
            id: id as u32,
            dx: dx as f32,
            dy: dy as f32,
        }
    });

    register_id_num2!(engine, ctx, "__engine_set_scale", |id, sx, sy| {
        ScriptCmd::SetScale {
            id: id as u32,
            sx: sx as f32,
            sy: sy as f32,
        }
    });

    let c = ctx.clone();
    engine.register_fn("__engine_play_animation", move |id: i64, name: String| {
        c.push(ScriptCmd::PlayAnimation {
            id: id as u32,
            animation_id: name,
        });
    });

    let c = ctx.clone();
    engine.register_fn(
        "__engine_play_animation_opts",
        move |id: i64, name: String, loop_: bool, restart: bool| {
            c.push(ScriptCmd::PlayAnimationWithOptions {
                id: id as u32,
                animation_id: name,
                loop_,
                restart,
                blend_s: 0.0,
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "__engine_play_animation_blend",
        move |id: i64, name: String, loop_: bool, restart: bool, blend: f64| {
            c.push(ScriptCmd::PlayAnimationWithOptions {
                id: id as u32,
                animation_id: name,
                loop_,
                restart,
                blend_s: (blend as f32).max(0.0),
            });
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "__engine_play_animation_blend",
        move |id: i64, name: String, loop_: bool, restart: bool, blend: INT| {
            c.push(ScriptCmd::PlayAnimationWithOptions {
                id: id as u32,
                animation_id: name,
                loop_,
                restart,
                blend_s: (blend as f32).max(0.0),
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn("__engine_play_next_animation", move |id: i64| {
        c.push(ScriptCmd::PlayNextAnimation { id: id as u32 });
    });

    let c = ctx.clone();
    engine.register_fn(
        "__engine_set_default_animation",
        move |id: i64, name: String| {
            c.push(ScriptCmd::SetDefaultAnimation {
                id: id as u32,
                animation_id: name,
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn("__engine_stop_animation", move |id: i64| {
        c.push(ScriptCmd::StopAnimation { id: id as u32 });
    });

    let c = ctx.clone();
    engine.register_fn(
        "__engine_set_physics",
        move |id: i64, enabled: bool, body_type: String| {
            c.push(ScriptCmd::SetPhysics {
                id: id as u32,
                enabled,
                body_type,
            });
        },
    );

    register_id_num3!(
        engine,
        ctx,
        "__engine_move_entity",
        |id, speed, dir_x, dir_y| ScriptCmd::MoveEntity {
            id: id as u32,
            speed: speed as f32,
            dir_x: dir_x as f32,
            dir_y: dir_y as f32,
        }
    );

    register_id_num3!(
        engine,
        ctx,
        "__engine_move_entity_facing",
        |id, speed, amount_x, dir_y| ScriptCmd::MoveEntityFacing {
            id: id as u32,
            speed: speed as f32,
            amount_x: amount_x as f32,
            dir_y: dir_y as f32,
        }
    );

    let c = ctx.clone();
    engine.register_fn("__engine_set_vsync", move |enabled: bool| {
        c.push(ScriptCmd::SetVsync { enabled });
    });

    if ctx.profile == ScriptEngineProfile::Engine2d {
        register_id_num3!(
            engine,
            ctx,
            "__engine_apply_kinematic_gravity",
            |id, speed_x, jump_speed_y, gravity| ScriptCmd::ApplyKinematicGravity {
                id: id as u32,
                speed_x: speed_x as f32,
                jump_speed_y: jump_speed_y as f32,
                gravity: gravity as f32,
            }
        );

        register_id_num3!(
            engine,
            ctx,
            "__engine_apply_kinematic_impulse",
            |id, dir_x, dir_y, impulse| ScriptCmd::ApplyKinematicImpulse {
                id: id as u32,
                dir_x: dir_x as f32,
                dir_y: dir_y as f32,
                impulse: impulse as f32,
            }
        );

        register_id_num3!(
            engine,
            ctx,
            "__engine_move_entity_slide",
            |id, dx, dy, speed| ScriptCmd::SlideEntity {
                id: id as u32,
                dx: dx as f32,
                dy: dy as f32,
                speed: speed as f32,
            }
        );

        let c = ctx.clone();
        engine.register_fn("__engine_move_control", move |id: i64, speed: f64| {
            let key = c
                .control_binding_key
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            let (dir_x, dir_y) = control_key_move_dir(&key);
            if dir_x.abs() + dir_y.abs() > f32::EPSILON {
                c.push(ScriptCmd::MoveEntity {
                    id: id as u32,
                    speed: speed as f32,
                    dir_x,
                    dir_y,
                });
            }
        });
        let c = ctx.clone();
        engine.register_fn("__engine_move_control", move |id: i64, speed: INT| {
            let key = c
                .control_binding_key
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            let (dir_x, dir_y) = control_key_move_dir(&key);
            if dir_x.abs() + dir_y.abs() > f32::EPSILON {
                c.push(ScriptCmd::MoveEntity {
                    id: id as u32,
                    speed: speed as f32,
                    dir_x,
                    dir_y,
                });
            }
        });

        let play_input_ctx = ctx.play_input.clone();
        engine.register_fn("__engine_mouse_world_x", move || {
            play_input_ctx
                .lock()
                .ok()
                .and_then(|g| g.mouse_world_2d)
                .map(|(x, _)| x as f64)
                .unwrap_or(0.0)
        });
        let play_input_ctx = ctx.play_input.clone();
        engine.register_fn("__engine_mouse_world_y", move || {
            play_input_ctx
                .lock()
                .ok()
                .and_then(|g| g.mouse_world_2d)
                .map(|(_, y)| y as f64)
                .unwrap_or(0.0)
        });

        register_projectile_fn!(engine, ctx, "__engine_fire_projectile");
    }

    if ctx.profile == ScriptEngineProfile::Engine3d {
        let c = ctx.clone();
        engine.register_fn("__engine_fp_press_key", move |key: String| {
            c.push(ScriptCmd::PlayControllerPressKey { key });
        });

        let c = ctx.clone();
        engine.register_fn("__engine_fp_jump", move || {
            c.push(ScriptCmd::PlayControllerJump);
        });

        let c = ctx.clone();
        engine.register_fn(
            "__engine_fp_move",
            move |forward: Dynamic, right: Dynamic| {
                c.push(ScriptCmd::PlayControllerMove {
                    forward: move_axis(&forward),
                    right: move_axis(&right),
                });
            },
        );

        let c = ctx.clone();
        engine.register_fn("__engine_fp_sprint", move || {
            c.push(ScriptCmd::PlayControllerSprint);
        });

        let c = ctx.clone();
        engine.register_fn("__engine_fp_crouch", move || {
            c.push(ScriptCmd::PlayControllerCrouch);
        });

        register_num_fn1!(engine, ctx, "__engine_fp_set_walk_speed", |speed| {
            ScriptCmd::PlayControllerSetWalkSpeed(speed as f32)
        });

        register_num_fn1!(engine, ctx, "__engine_fp_set_sprint_multiplier", |mult| {
            ScriptCmd::PlayControllerSetSprintMultiplier(mult as f32)
        });

        register_num_fn1!(engine, ctx, "__engine_fp_set_jump_speed", |speed| {
            ScriptCmd::PlayControllerSetJumpSpeed(speed as f32)
        });

        register_num_fn1!(engine, ctx, "__engine_fp_set_crouch_speed", |speed| {
            ScriptCmd::PlayControllerSetCrouchSpeed(speed as f32)
        });

        let c = ctx.clone();
        engine.register_fn(
            "__engine_request_animation",
            move |id: i64, name: String, priority: i64, speed: f64, loop_: bool, once: bool| {
                c.push(ScriptCmd::RequestAnimation {
                    id: id as u32,
                    animation_id: name,
                    priority: priority.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
                    speed: speed as f32,
                    loop_,
                    once,
                });
            },
        );

        let c = ctx.clone();
        engine.register_fn("__engine_set_taa", move |enabled: bool| {
            c.push(ScriptCmd::SetTaa { enabled });
        });

        let c = ctx.clone();
        engine.register_fn(
            "__engine_set_camera_filter",
            move |name: String, enabled: bool| {
                c.push(ScriptCmd::SetCameraFilter { name, enabled });
            },
        );

        let c = ctx.clone();
        engine.register_fn(
            "__engine_set_camera_filter_param",
            move |name: String, value: f64| {
                c.push(ScriptCmd::SetCameraFilterParam {
                    name,
                    value: value as f32,
                });
            },
        );
        let c = ctx.clone();
        engine.register_fn(
            "__engine_set_camera_filter_param",
            move |name: String, value: INT| {
                c.push(ScriptCmd::SetCameraFilterParam {
                    name,
                    value: value as f32,
                });
            },
        );

        register_num4!(
            engine,
            ctx,
            "__engine_set_camera_border_color",
            |r, g, b, a| ScriptCmd::SetCameraBorderColor {
                color: [r as f32, g as f32, b as f32, a as f32]
            }
        );

        let c = ctx.clone();
        engine.register_fn("__engine_set_active_player_ui", move |screen_id: String| {
            c.push(ScriptCmd::SetActivePlayerUiScreen { screen_id });
        });

        let c = ctx.clone();
        engine.register_fn("__engine_clear_active_player_ui", move || {
            c.push(ScriptCmd::ClearActivePlayerUiScreen);
        });

        let c = ctx.clone();
        engine.register_fn("__engine_activate_ui", move |kind: String, id: String| {
            c.push(ScriptCmd::ActivateUi { kind, id });
        });

        let screen_ctx = ctx.player_ui_active_screen.clone();
        engine.register_fn("__engine_get_active_player_ui", move || {
            screen_ctx
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_default()
        });

        let c = ctx.clone();
        engine.register_fn("__engine_set_graphics_texture_tier", move |tier: String| {
            c.push(ScriptCmd::SetGraphicsTextureTier { tier });
        });

        let tier_ctx = ctx.graphics_texture_tier.clone();
        engine.register_fn("__engine_get_graphics_texture_tier", move || {
            tier_ctx
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_else(|| "medium".to_string())
        });

        let c = ctx.clone();
        engine.register_fn("__engine_set_reflection_tier", move |tier: String| {
            c.push(ScriptCmd::SetReflectionTier { tier });
        });

        let c = ctx.clone();
        engine.register_fn("__engine_set_rt_tier", move |tier: String| {
            c.push(ScriptCmd::SetRtTier { tier });
        });

        let c = ctx.clone();
        engine.register_fn("__engine_set_reflection_mode", move |mode: String| {
            c.push(ScriptCmd::SetReflectionMode { mode });
        });

        let c = ctx.clone();
        engine.register_fn("__engine_set_shadow_tier", move |tier: String| {
            c.push(ScriptCmd::SetShadowTier { tier });
        });

        let shadow_ctx = ctx.shadow_tier.clone();
        engine.register_fn("__engine_get_shadow_tier", move || {
            shadow_ctx
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_else(|| "low".to_string())
        });

        let reflection_mode_ctx = ctx.reflection_mode.clone();
        engine.register_fn("__engine_get_reflection_mode", move || {
            reflection_mode_ctx
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_else(|| "off".to_string())
        });

        let vsync_ctx = ctx.vsync_enabled.clone();
        engine.register_fn("__engine_get_vsync", move || {
            vsync_ctx.lock().ok().map(|g| *g).unwrap_or(true)
        });

        let taa_ctx = ctx.taa_enabled.clone();
        engine.register_fn("__engine_get_taa", move || {
            taa_ctx.lock().ok().map(|g| *g).unwrap_or(false)
        });

        let c = ctx.clone();
        engine.register_fn("__engine_ui_show_menu", move |screen_id: String| {
            c.push(ScriptCmd::UiShowMenu { screen_id });
        });
        let c = ctx.clone();
        engine.register_fn("__engine_play_sound", move |name: String| {
            c.push(ScriptCmd::PlaySound { name });
        });
        let c = ctx.clone();
        engine.register_fn(
            "__engine_play_sound_at",
            move |name: String,
                  x: Dynamic,
                  y: Dynamic,
                  z: Dynamic,
                  volume: Dynamic,
                  pitch: Dynamic| {
                c.push(ScriptCmd::PlaySoundAt {
                    name,
                    position: [
                        script_number(&x, 0.0),
                        script_number(&y, 0.0),
                        script_number(&z, 0.0),
                    ],
                    volume: script_number(&volume, 1.0),
                    pitch: script_number(&pitch, 1.0),
                });
            },
        );
        let settings_ctx = ctx.footstep_settings.clone();
        engine.register_fn("__engine_footstep_settings", move || {
            settings_ctx
                .lock()
                .map(|settings| settings.rhai_map())
                .unwrap_or_default()
        });
        let c = ctx.clone();
        engine.register_fn(
            "__engine_set_footstep_setting",
            move |key: String, value: Dynamic| {
                c.push(ScriptCmd::SetFootstepSetting {
                    key,
                    value: script_number(&value, 1.0),
                });
            },
        );
        let c = ctx.clone();
        engine.register_fn(
            "__engine_set_footstep_entity",
            move |id: i64, enabled: bool, intensity: Dynamic| {
                c.push(ScriptCmd::SetFootstepEntity {
                    id: id.clamp(0, i64::from(u32::MAX)) as u32,
                    enabled,
                    intensity: script_number(&intensity, 1.0),
                });
            },
        );
        let c = ctx.clone();
        engine.register_fn(
            "__engine_play_footstep",
            move |material: String,
                  sound: String,
                  x: Dynamic,
                  y: Dynamic,
                  z: Dynamic,
                  volume: Dynamic| {
                c.push(ScriptCmd::PlayFootstep {
                    material,
                    sound,
                    position: [
                        script_number(&x, 0.0),
                        script_number(&y, 0.0),
                        script_number(&z, 0.0),
                    ],
                    volume: script_number(&volume, 1.0),
                });
            },
        );
        let c = ctx.clone();
        engine.register_fn(
            "__engine_ui_set_sound",
            move |target: Dynamic, slot: String, value: String| {
                let target = ui_sound_target(&target);
                if let Ok(mut sounds) = c.ui_menu_sounds.lock() {
                    sounds.insert((target.clone(), slot.clone()), value.clone());
                }
                c.push(ScriptCmd::UiSetSound {
                    target,
                    slot,
                    value,
                });
            },
        );
        let sounds_ctx = ctx.ui_menu_sounds.clone();
        engine.register_fn("__engine_ui_sound", move |target: Dynamic, slot: String| {
            let target = ui_sound_target(&target);
            let sounds = sounds_ctx.lock().ok();
            sounds
                .and_then(|sounds| sounds.get(&(target, slot)).cloned())
                .unwrap_or_default()
        });
        let slots_ctx = ctx.ui_menu_slots.clone();
        engine.register_fn("__engine_ui_slot", move |id: i64| -> INT {
            let id = u32::try_from(id).unwrap_or(0);
            slots_ctx
                .lock()
                .ok()
                .and_then(|slots| slots.get(&id).copied())
                .unwrap_or(0) as INT
        });
        let c = ctx.clone();
        engine.register_fn("__engine_ui_hide_menu", move || {
            c.push(ScriptCmd::UiHideMenu);
        });
        let c = ctx.clone();
        engine.register_fn("__engine_ui_toggle_menu", move |screen_id: String| {
            c.push(ScriptCmd::UiToggleMenu { screen_id });
        });
        let menu_open_ctx = ctx.ui_menu_open.clone();
        engine.register_fn("__engine_ui_is_open", move || {
            menu_open_ctx.lock().ok().map(|g| *g).unwrap_or(false)
        });
        let c = ctx.clone();
        engine.register_fn("__engine_ui_set_text", move |id: i64, text: String| {
            c.push(ScriptCmd::UiSetText {
                id: u32::try_from(id).unwrap_or(0),
                text,
            });
        });
        let c = ctx.clone();
        engine.register_fn("__engine_ui_set_visible", move |id: i64, visible: bool| {
            c.push(ScriptCmd::UiSetVisible {
                id: u32::try_from(id).unwrap_or(0),
                visible,
            });
        });
        register_id_num4!(engine, ctx, "__engine_ui_set_color", id, |r, g, b, a| {
            ScriptCmd::UiSetColor {
                id: u32::try_from(id).unwrap_or(0),
                r: r as f32,
                g: g as f32,
                b: b as f32,
                a: a as f32,
            }
        });
        register_id_text_num4!(
            engine,
            ctx,
            "__engine_ui_add_button",
            id,
            text,
            |x, y, width, height| ScriptCmd::UiAddButton {
                id: u32::try_from(id).unwrap_or(0),
                text,
                center_x: x as f32,
                center_y: y as f32,
                width: width as f32,
                height: height as f32,
            }
        );
        let c = ctx.clone();
        engine.register_fn("__engine_ui_remove_element", move |id: i64| {
            c.push(ScriptCmd::UiRemoveElement {
                id: u32::try_from(id).unwrap_or(0),
            });
        });

        let refl_ctx = ctx.reflection_tier.clone();
        engine.register_fn("__engine_get_reflection_tier", move || {
            refl_ctx
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_else(|| "off".to_string())
        });

        macro_rules! motion {
            ($name:literal, |$m:ident| $value:expr) => {
                let input = ctx.play_input.clone();
                engine.register_fn($name, move || {
                    let $m = input.lock().map(|g| g.character).unwrap_or_default();
                    $value
                });
            };
        }
        motion!("__engine_fp_is_crouching", |m| m.crouching);
        motion!("__engine_fp_is_moving", |m| m.moving);
        motion!("__engine_fp_is_moving_back", |m| m.moving_back);
        motion!("__engine_fp_is_on_floor", |m| m.on_floor);
        motion!("__engine_fp_is_rising", |m| m.rising);
        motion!("__engine_fp_air_time", |m| f64::from(m.air_time));
        motion!("__engine_fp_ground_time", |m| f64::from(m.ground_time));
        motion!("__engine_fp_last_air_time", |m| f64::from(m.last_air_time));
        motion!("__engine_fp_look_pitch", |m| f64::from(m.look_pitch));
        motion!("__engine_fp_look_yaw", |m| f64::from(m.look_yaw));

        let play_input_ctx = ctx.play_input.clone();
        engine.register_fn("__engine_play_aim_dir_x", move || {
            play_input_ctx
                .lock()
                .ok()
                .and_then(|g| g.play_aim_dir_3d)
                .map(|(x, _, _)| x as f64)
                .unwrap_or(0.0)
        });
        let play_input_ctx = ctx.play_input.clone();
        engine.register_fn("__engine_play_aim_dir_y", move || {
            play_input_ctx
                .lock()
                .ok()
                .and_then(|g| g.play_aim_dir_3d)
                .map(|(_, y, _)| y as f64)
                .unwrap_or(0.0)
        });
        let play_input_ctx = ctx.play_input.clone();
        engine.register_fn("__engine_play_aim_dir_z", move || {
            play_input_ctx
                .lock()
                .ok()
                .and_then(|g| g.play_aim_dir_3d)
                .map(|(_, _, z)| z as f64)
                .unwrap_or(-1.0)
        });

        // ── Sistema de interacción (tooltip sobre entidades) ─────────────────────
        let interaction_ctx = ctx.interaction.clone();
        engine.register_fn("__engine_interact_target", move || {
            interaction_ctx
                .lock()
                .ok()
                .and_then(|g| g.target)
                .map(|id| id as f64)
                .unwrap_or(-1.0)
        });
        let interaction_ctx = ctx.interaction.clone();
        engine.register_fn("__engine_interact_pressed", move || {
            interaction_ctx.lock().map(|g| g.pressed).unwrap_or(false)
        });
        let interaction_ctx = ctx.interaction.clone();
        engine.register_fn("__engine_interact_distance", move || {
            interaction_ctx
                .lock()
                .map(|g| g.distance as f64)
                .unwrap_or(0.0)
        });

        let c = ctx.clone();
        engine.register_fn(
            "__engine_set_interactable",
            move |id: i64, enabled: bool| {
                c.push(ScriptCmd::SetInteractable {
                    id: id as u32,
                    enabled,
                });
            },
        );
        let c = ctx.clone();
        engine.register_fn("__engine_despawn_entity", move |id: i64| {
            c.push(ScriptCmd::DespawnEntity { id: id as u32 });
        });

        let c = ctx.clone();
        engine.register_fn("__engine_remove_particle_emitter", move |id: i64| {
            c.push(ScriptCmd::RemoveParticleEmitter { id: id as u64 });
        });
        let emitter_ctx = ctx.particle_emitters.clone();
        engine.register_fn("__engine_has_particle_emitter", move |id: i64| {
            emitter_ctx
                .lock()
                .map(|ids| ids.contains(&(id as u64)))
                .unwrap_or(false)
        });
        register_particle_emitter_fn!(engine, ctx, "__engine_add_particle_emitter");

        register_projectile_fn!(engine, ctx, "__engine_fire_projectile");
        register_level_api(engine, ctx);
        register_entity_api(engine, ctx);
    }
    register_input_api(engine, ctx);

    // Vida global del jugador: API disponible en ambos motores (2D y 3D), por eso el
    // registro va fuera del bloque Engine3d de arriba. Son natives GLOBALES
    // (`damage_life(engine_map, …)`): Rhai despacha `engine.damage_life(…)`
    // contra la función global cuando el mapa del preámbulo no trae la clave
    // (una clausura en el mapa tiene aridad fija y bloquearía el fallback).
    // Enteros (i64) y floats (f64) van registrados por separado: Rhai no
    // convierte literales enteros a f64 al llamar natives.
    macro_rules! register_life_fn {
        ($name:literal, $variant:ident, $field:ident) => {
            let c = ctx.clone();
            engine.register_fn($name, move |_engine: rhai::Map, amount: f64| {
                c.push(ScriptCmd::$variant {
                    $field: amount as f32,
                });
            });
            let c = ctx.clone();
            engine.register_fn($name, move |_engine: rhai::Map, amount: INT| {
                c.push(ScriptCmd::$variant {
                    $field: amount as f32,
                });
            });
        };
    }
    register_life_fn!("damage_life", DamageLife, amount);
    register_life_fn!("heal_life", HealLife, amount);
    register_life_fn!("set_life", SetLife, value);
    register_life_fn!("set_max_life", SetMaxLife, value);
    let c = ctx.clone();
    engine.register_fn("__engine_set_belt_active", move |active: bool| {
        c.push(ScriptCmd::SetBeltActive { active });
    });
    let c = ctx.clone();
    engine.register_fn("__engine_set_inventory_active", move |active: bool| {
        c.push(ScriptCmd::SetInventoryActive { active });
    });
    // `life()`: vida global actual.
    let life_ctx = ctx.life_values.clone();
    engine.register_fn("life", move |_engine: rhai::Map| -> f64 {
        read_life(&life_ctx)
    });
}

fn read_life(values: &std::sync::Mutex<std::collections::HashMap<String, f32>>) -> f64 {
    values
        .lock()
        .ok()
        .and_then(|values| {
            values
                .get(crate::player_ui::config::PLAYER_LIFE_READBACK_KEY)
                .copied()
        })
        .map_or(0.0, f64::from)
}
