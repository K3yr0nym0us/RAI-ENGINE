use std::sync::{Arc, Mutex};

use rhai::{Dynamic, Engine, INT, Map};

use crate::i18n::{LocaleId, TextArguments};

use super::i18n::ScriptI18nState;
use super::interaction::InteractionState;
use super::play_script_input::PlayScriptInput;
use super::script_cmd::ScriptCmd;

/// Dirección XY estándar para una tecla de control (2D / side-scroller).
fn control_key_move_dir(key: &str) -> (f32, f32) {
    match key {
        "A" | "D-LEFT" => (-1.0, 0.0),
        "D" | "D-RIGHT" => (1.0, 0.0),
        "W" | "D-UP" => (0.0, 1.0),
        "S" | "D-DOWN" => (0.0, -1.0),
        _ => (0.0, 0.0),
    }
}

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

macro_rules! register_key_num4 {
    ($engine:expr, $ctx:expr, $name:expr, $key:ident, |$a:ident, $b:ident, $c:ident, $d:ident| $cmd:expr) => {{
        macro_rules! reg_key4 {
            ($t1:ty, $t2:ty, $t3:ty, $t4:ty) => {{
                let api = $ctx.clone();
                $engine.register_fn(
                    $name,
                    move |$key: String, $a: $t1, $b: $t2, $c: $t3, $d: $t4| {
                        api.clone().push($cmd);
                    },
                );
            }};
        }
        reg_key4!(f64, f64, f64, f64);
        reg_key4!(INT, INT, INT, INT);
        reg_key4!(INT, f64, f64, f64);
        reg_key4!(f64, INT, f64, f64);
        reg_key4!(f64, f64, INT, f64);
        reg_key4!(f64, f64, f64, INT);
        reg_key4!(INT, INT, f64, f64);
        reg_key4!(INT, f64, INT, f64);
        reg_key4!(INT, f64, f64, INT);
        reg_key4!(f64, INT, INT, f64);
        reg_key4!(f64, INT, f64, INT);
        reg_key4!(f64, f64, INT, INT);
        reg_key4!(INT, INT, INT, f64);
        reg_key4!(INT, INT, f64, INT);
        reg_key4!(INT, f64, INT, INT);
        reg_key4!(f64, INT, INT, INT);
    }};
}

macro_rules! register_key_text_num4 {
    ($engine:expr, $ctx:expr, $name:expr, $key:ident, $text:ident, |$a:ident, $b:ident, $c:ident, $d:ident| $cmd:expr) => {{
        macro_rules! reg_key_text4 {
            ($t1:ty, $t2:ty, $t3:ty, $t4:ty) => {{
                let api = $ctx.clone();
                $engine.register_fn(
                    $name,
                    move |$key: String, $text: String, $a: $t1, $b: $t2, $c: $t3, $d: $t4| {
                        api.clone().push($cmd);
                    },
                );
            }};
        }
        reg_key_text4!(f64, f64, f64, f64);
        reg_key_text4!(INT, INT, INT, INT);
        reg_key_text4!(INT, f64, f64, f64);
        reg_key_text4!(f64, INT, f64, f64);
        reg_key_text4!(f64, f64, INT, f64);
        reg_key_text4!(f64, f64, f64, INT);
        reg_key_text4!(INT, INT, f64, f64);
        reg_key_text4!(INT, f64, INT, f64);
        reg_key_text4!(INT, f64, f64, INT);
        reg_key_text4!(f64, INT, INT, f64);
        reg_key_text4!(f64, INT, f64, INT);
        reg_key_text4!(f64, f64, INT, INT);
        reg_key_text4!(INT, INT, INT, f64);
        reg_key_text4!(INT, INT, f64, INT);
        reg_key_text4!(INT, f64, INT, INT);
        reg_key_text4!(f64, INT, INT, INT);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptEngineProfile {
    Engine2d,
    Engine3d,
}

#[derive(Clone)]
pub struct ScriptApiContext {
    pub cmds: Arc<Mutex<Vec<ScriptCmd>>>,
    pub player_ui_active_screen: Arc<Mutex<Option<String>>>,
    pub graphics_texture_tier: Arc<Mutex<String>>,
    pub reflection_tier: Arc<Mutex<String>>,
    pub shadow_tier: Arc<Mutex<String>>,
    pub reflection_mode: Arc<Mutex<String>>,
    pub vsync_enabled: Arc<Mutex<bool>>,
    pub taa_enabled: Arc<Mutex<bool>>,
    /// ¿Hay un menú UI abierto en play?
    pub ui_menu_open: Arc<Mutex<bool>>,
    /// Vida actual por `key` de barra de vida (readback para `engine.life`).
    pub life_values: Arc<Mutex<std::collections::HashMap<String, f32>>>,
    /// Tecla del binding activo en scripts de control 2D (`move_control`).
    pub control_binding_key: Arc<Mutex<String>>,
    /// Input de juego (ratón / cruceta) para scripts de control en play.
    pub play_input: Arc<Mutex<PlayScriptInput>>,
    /// Estado de interacción (objetivo bajo la mira y pulsación), writable por el motor.
    pub interaction: Arc<Mutex<InteractionState>>,
    /// Ids vivos de emisores de partículas, writable por el motor (solo 3D).
    pub particle_emitters: Arc<Mutex<Vec<u64>>>,
    /// Catálogos y selección de idioma compartidos por todas las funciones Rhai.
    pub i18n: Arc<Mutex<ScriptI18nState>>,
    pub profile: ScriptEngineProfile,
}

impl ScriptApiContext {
    pub fn new(profile: ScriptEngineProfile) -> Self {
        Self {
            cmds: Arc::new(Mutex::new(Vec::new())),
            player_ui_active_screen: Arc::new(Mutex::new(None)),
            graphics_texture_tier: Arc::new(Mutex::new("low".to_string())),
            reflection_tier: Arc::new(Mutex::new("off".to_string())),
            shadow_tier: Arc::new(Mutex::new("low".to_string())),
            reflection_mode: Arc::new(Mutex::new("off".to_string())),
            vsync_enabled: Arc::new(Mutex::new(true)),
            taa_enabled: Arc::new(Mutex::new(false)),
            ui_menu_open: Arc::new(Mutex::new(false)),
            life_values: Arc::new(Mutex::new(std::collections::HashMap::new())),
            control_binding_key: Arc::new(Mutex::new(String::new())),
            play_input: Arc::new(Mutex::new(PlayScriptInput::default())),
            interaction: Arc::new(Mutex::new(InteractionState::default())),
            particle_emitters: Arc::new(Mutex::new(Vec::new())),
            i18n: Arc::new(Mutex::new(ScriptI18nState::default())),
            profile,
        }
    }

    pub fn drain_cmds(&self) -> Vec<ScriptCmd> {
        self.cmds
            .lock()
            .map(|mut g| g.drain(..).collect())
            .unwrap_or_default()
    }

    fn push(&self, cmd: ScriptCmd) {
        if let Ok(mut g) = self.cmds.lock() {
            g.push(cmd);
        }
    }
}

fn rhai_value_to_json(value: &Dynamic) -> Result<serde_json::Value, String> {
    if value.is_unit() {
        return Ok(serde_json::Value::Null);
    }
    if let Ok(value) = value.as_int() {
        return Ok(serde_json::Value::from(value));
    }
    if let Ok(value) = value.as_float() {
        return serde_json::Number::from_f64(value)
            .map(serde_json::Value::Number)
            .ok_or_else(|| format!("non-finite float {value} cannot be converted to JSON"));
    }
    if let Ok(value) = value.as_bool() {
        return Ok(serde_json::Value::Bool(value));
    }
    if let Ok(value) = value.as_immutable_string_ref() {
        return Ok(serde_json::Value::String(value.to_string()));
    }
    if let Ok(values) = value.as_array_ref() {
        return values
            .iter()
            .map(rhai_value_to_json)
            .collect::<Result<Vec<_>, _>>()
            .map(serde_json::Value::Array);
    }
    if let Ok(values) = value.as_map_ref() {
        return values
            .iter()
            .map(|(key, value)| rhai_value_to_json(value).map(|value| (key.to_string(), value)))
            .collect::<Result<serde_json::Map<_, _>, _>>()
            .map(serde_json::Value::Object);
    }

    Err(format!(
        "unsupported Rhai value type: {}",
        value.type_name()
    ))
}

fn rhai_map_to_arguments(values: Map) -> Result<TextArguments, String> {
    values
        .into_iter()
        .map(|(key, value)| Ok((key.to_string(), rhai_value_to_json(&value)?)))
        .collect()
}

fn decimal_count_json(count: f64) -> Result<serde_json::Value, String> {
    serde_json::Number::from_f64(count)
        .map(serde_json::Value::Number)
        .ok_or_else(|| format!("count must be a finite decimal, got {count}"))
}

fn register_i18n_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    let language_ctx = ctx.i18n.clone();
    engine.register_fn(
        "__engine_set_language",
        move |language: String| match LocaleId::parse(&language) {
            Ok(language) => language_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .set_language(language),
            Err(error) => log::warn!("[scripting] set_language({language:?}): {error}"),
        },
    );

    let locale_ctx = ctx.i18n.clone();
    engine.register_fn(
        "__engine_set_locale",
        move |locale: String| match LocaleId::parse(&locale) {
            Ok(locale) => locale_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .set_locale(locale),
            Err(error) => log::warn!("[scripting] set_locale({locale:?}): {error}"),
        },
    );

    let language_ctx = ctx.i18n.clone();
    engine.register_fn("__engine_get_language", move || {
        language_ctx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .active_language
            .to_string()
    });

    let locale_ctx = ctx.i18n.clone();
    engine.register_fn("__engine_get_locale", move || {
        locale_ctx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .formatting_locale
            .to_string()
    });

    for name in ["__engine_tr", "tr"] {
        let i18n_ctx = ctx.i18n.clone();
        engine.register_fn(name, move |key: String| {
            i18n_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .translate(&key, None)
        });

        let i18n_ctx = ctx.i18n.clone();
        engine.register_fn(name, move |key: String, source: String| {
            i18n_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .translate(&key, Some(&source))
        });
    }

    let i18n_ctx = ctx.i18n.clone();
    engine.register_fn("tr_n", move |key: String, count: INT| {
        i18n_ctx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .translate_plural(&key, serde_json::Value::from(count), None)
    });

    let i18n_ctx = ctx.i18n.clone();
    engine.register_fn(
        "tr_n",
        move |key: String, count: f64| match decimal_count_json(count) {
            Ok(count) => i18n_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .translate_plural(&key, count, None),
            Err(error) => {
                log::warn!("[scripting] tr_n({key:?}, {count}): {error}");
                String::new()
            }
        },
    );

    let i18n_ctx = ctx.i18n.clone();
    engine.register_fn("tr_n", move |key: String, count: INT, source: String| {
        i18n_ctx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .translate_plural(&key, serde_json::Value::from(count), Some(&source))
    });

    let i18n_ctx = ctx.i18n.clone();
    engine.register_fn("tr_n", move |key: String, count: f64, source: String| {
        match decimal_count_json(count) {
            Ok(count) => i18n_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .translate_plural(&key, count, Some(&source)),
            Err(error) => {
                log::warn!("[scripting] tr_n({key:?}, {count}): {error}");
                String::new()
            }
        }
    });

    let i18n_ctx = ctx.i18n.clone();
    engine.register_fn(
        "tr_fmt",
        move |key: String, args: Map| match rhai_map_to_arguments(args) {
            Ok(arguments) => i18n_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .translate_with_arguments(&key, &arguments, None),
            Err(error) => {
                log::warn!("[scripting] tr_fmt({key:?}): {error}");
                String::new()
            }
        },
    );

    let i18n_ctx = ctx.i18n.clone();
    engine.register_fn("tr_fmt", move |key: String, args: Map, source: String| {
        match rhai_map_to_arguments(args) {
            Ok(arguments) => i18n_ctx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .translate_with_arguments(&key, &arguments, Some(&source)),
            Err(error) => {
                log::warn!("[scripting] tr_fmt({key:?}): {error}");
                String::new()
            }
        }
    });
}

pub fn register_native_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    register_i18n_api(engine, ctx);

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
            name,
        });
    });

    let c = ctx.clone();
    engine.register_fn(
        "__engine_play_animation_opts",
        move |id: i64, name: String, loop_: bool, restart: bool| {
            c.push(ScriptCmd::PlayAnimationWithOptions {
                id: id as u32,
                name,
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
                name,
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
                name,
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
                name,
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

        register_num_fn1!(engine, ctx, "__engine_fp_set_walk_speed", |speed| {
            ScriptCmd::PlayControllerSetWalkSpeed(speed as f32)
        });

        register_num_fn1!(engine, ctx, "__engine_fp_set_sprint_multiplier", |mult| {
            ScriptCmd::PlayControllerSetSprintMultiplier(mult as f32)
        });

        register_num_fn1!(engine, ctx, "__engine_fp_set_jump_speed", |speed| {
            ScriptCmd::PlayControllerSetJumpSpeed(speed as f32)
        });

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
        engine.register_fn(
            "__engine_set_active_player_ui_by_name",
            move |name: String| {
                c.push(ScriptCmd::SetActivePlayerUiScreenByName { name });
            },
        );

        let c = ctx.clone();
        engine.register_fn("__engine_clear_active_player_ui", move || {
            c.push(ScriptCmd::ClearActivePlayerUiScreen);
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
        engine.register_fn("__engine_ui_set_text", move |key: String, text: String| {
            c.push(ScriptCmd::UiSetText { key, text });
        });
        let c = ctx.clone();
        engine.register_fn(
            "__engine_ui_set_visible",
            move |key: String, visible: bool| {
                c.push(ScriptCmd::UiSetVisible { key, visible });
            },
        );
        register_key_num4!(engine, ctx, "__engine_ui_set_color", key, |r, g, b, a| {
            ScriptCmd::UiSetColor {
                key,
                r: r as f32,
                g: g as f32,
                b: b as f32,
                a: a as f32,
            }
        });
        register_key_text_num4!(
            engine,
            ctx,
            "__engine_ui_add_button",
            key,
            text,
            |x, y, width, height| ScriptCmd::UiAddButton {
                key,
                text,
                center_x: x as f32,
                center_y: y as f32,
                width: width as f32,
                height: height as f32,
            }
        );
        let c = ctx.clone();
        engine.register_fn("__engine_ui_remove_element", move |key: String| {
            c.push(ScriptCmd::UiRemoveElement { key });
        });

        let refl_ctx = ctx.reflection_tier.clone();
        engine.register_fn("__engine_get_reflection_tier", move || {
            refl_ctx
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_else(|| "off".to_string())
        });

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
    }

    // Barras de vida: API disponible en ambos motores (2D y 3D), por eso el
    // registro va fuera del bloque Engine3d de arriba. Son natives GLOBALES
    // (`damage_life(engine_map, …)`): Rhai despacha `engine.damage_life(…)`
    // contra la función global cuando el mapa del preámbulo no trae la clave
    // (una clausura en el mapa tiene aridad fija y bloquearía el fallback).
    // Así conviven por nº/tipo de argumentos:
    // - firma nueva sin clave: `(mapa, amount)` / `(mapa, value)`;
    // - shim de compatibilidad: `(mapa, clave, amount)` con la clave ignorada
    //   (scripts viejos `damage_life("life", 50)` siguen funcionando).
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
            let c = ctx.clone();
            engine.register_fn(
                $name,
                move |_engine: rhai::Map, _key: String, amount: f64| {
                    c.push(ScriptCmd::$variant {
                        $field: amount as f32,
                    });
                },
            );
            let c = ctx.clone();
            engine.register_fn(
                $name,
                move |_engine: rhai::Map, _key: String, amount: INT| {
                    c.push(ScriptCmd::$variant {
                        $field: amount as f32,
                    });
                },
            );
        };
    }
    register_life_fn!("damage_life", DamageLife, amount);
    register_life_fn!("heal_life", HealLife, amount);
    register_life_fn!("set_life", SetLife, value);
    let c = ctx.clone();
    engine.register_fn("__engine_set_belt_active", move |active: bool| {
        c.push(ScriptCmd::SetBeltActive { active });
    });
    let c = ctx.clone();
    engine.register_fn("__engine_set_inventory_active", move |active: bool| {
        c.push(ScriptCmd::SetInventoryActive { active });
    });
    // `life()` sin argumentos: current de la barra ACTIVA (centinela que
    // sincroniza el motor). Shim `life(key)`: misma lectura, clave ignorada
    // (sin centinela cae a la entrada por clave real de syncs antiguos).
    let life_ctx = ctx.life_values.clone();
    engine.register_fn("life", move |_engine: rhai::Map| -> f64 {
        life_ctx
            .lock()
            .ok()
            .and_then(|g| {
                g.get(crate::player_ui::config::LIFE_BAR_ACTIVE_READBACK_KEY)
                    .copied()
            })
            .map(|v| v as f64)
            .unwrap_or(0.0)
    });
    let life_ctx = ctx.life_values.clone();
    engine.register_fn("life", move |_engine: rhai::Map, key: String| -> f64 {
        life_ctx
            .lock()
            .ok()
            .and_then(|g| {
                g.get(crate::player_ui::config::LIFE_BAR_ACTIVE_READBACK_KEY)
                    .copied()
                    .or_else(|| g.get(&key).copied())
            })
            .map(|v| v as f64)
            .unwrap_or(0.0)
    });
}

pub fn api_preamble(profile: ScriptEngineProfile) -> &'static str {
    match profile {
        ScriptEngineProfile::Engine2d => API_PREAMBLE_2D,
        ScriptEngineProfile::Engine3d => API_PREAMBLE_3D,
    }
}

const API_PREAMBLE_2D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    move_to: |id, x, y| { __engine_move_to(id, x, y); },
    translate: |id, dx, dy| { __engine_translate(id, dx, dy); },
    set_scale: |id, sx, sy| { __engine_set_scale(id, sx, sy); },
    play_animation: |id, name| { __engine_play_animation(id, name); },
    play_animation_restart: |id, name| { __engine_play_animation_opts(id, name, true, true); },
    play_animation_loop: |id, name, loop_| { __engine_play_animation_opts(id, name, loop_, false); },
    play_animation_ex: |id, name, loop_, restart| { __engine_play_animation_opts(id, name, loop_, restart); },
    play_animation_blend: |id, name, loop_, restart, blend| { __engine_play_animation_blend(id, name, loop_, restart, blend); },
    set_default_animation: |id, name| { __engine_set_default_animation(id, name); },
    stop_animation: |id| { __engine_stop_animation(id); },
    set_physics: |id, enabled, body_type| { __engine_set_physics(id, enabled, body_type); },
    move_entity: |id, speed, dir_x, dir_y| { __engine_move_entity(id, speed, dir_x, dir_y); },
    move_entity_facing: |id, speed, amount_x, dir_y| { __engine_move_entity_facing(id, speed, amount_x, dir_y); },
    apply_kinematic_gravity: |id, speed_x, jump_speed_y, gravity| { __engine_apply_kinematic_gravity(id, speed_x, jump_speed_y, gravity); },
    apply_kinematic_impulse: |id, dir_x, dir_y, impulse| { __engine_apply_kinematic_impulse(id, dir_x, dir_y, impulse); },
    move_entity_slide: |id, dx, dy, speed| { __engine_move_entity_slide(id, dx, dy, speed); },
    move_control: |id, speed| { __engine_move_control(id, speed); },
    set_vsync: |enabled| { __engine_set_vsync(enabled); },
    is_play_mode: || { __engine_is_play_mode() },
    mouse_world_x: || { __engine_mouse_world_x() },
    mouse_world_y: || { __engine_mouse_world_y() },
    fire_projectile: |template_id, from_id, dir_x, dir_y, dir_z| { __engine_fire_projectile(template_id, from_id, dir_x, dir_y, dir_z); },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
};
"#;

const API_PREAMBLE_3D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    move_to: |id, x, y| { __engine_move_to(id, x, y); },
    translate: |id, dx, dy| { __engine_translate(id, dx, dy); },
    set_scale: |id, sx, sy| { __engine_set_scale(id, sx, sy); },
    play_animation: |id, name| { __engine_play_animation(id, name); },
    play_animation_restart: |id, name| { __engine_play_animation_opts(id, name, true, true); },
    play_animation_loop: |id, name, loop_| { __engine_play_animation_opts(id, name, loop_, false); },
    play_animation_ex: |id, name, loop_, restart| { __engine_play_animation_opts(id, name, loop_, restart); },
    play_animation_blend: |id, name, loop_, restart, blend| { __engine_play_animation_blend(id, name, loop_, restart, blend); },
    play_next_animation: |id| { __engine_play_next_animation(id); },
    set_default_animation: |id, name| { __engine_set_default_animation(id, name); },
    stop_animation: |id| { __engine_stop_animation(id); },
    set_physics: |id, enabled, body_type| { __engine_set_physics(id, enabled, body_type); },
    move_entity: |id, speed, dir_x, dir_y| { __engine_move_entity(id, speed, dir_x, dir_y); },
    move_entity_facing: |id, speed, amount_x, dir_y| { __engine_move_entity_facing(id, speed, amount_x, dir_y); },
    set_vsync: |enabled| { __engine_set_vsync(enabled); },
    is_play_mode: || { __engine_is_play_mode() },
    set_taa: |enabled| { __engine_set_taa(enabled); },
    set_camera_filter: |name, enabled| { __engine_set_camera_filter(name, enabled); },
    set_camera_filter_param: |name, value| { __engine_set_camera_filter_param(name, value); },
    set_camera_border_color: |r, g, b, a| { __engine_set_camera_border_color(r, g, b, a); },
    fp_press_key: |key| { __engine_fp_press_key(key); },
    fp_jump: || { __engine_fp_jump(); },
    fp_set_walk_speed: |speed| { __engine_fp_set_walk_speed(speed); },
    fp_set_sprint_multiplier: |mult| { __engine_fp_set_sprint_multiplier(mult); },
    fp_set_jump_speed: |speed| { __engine_fp_set_jump_speed(speed); },
    set_active_player_ui: |screen_id| { __engine_set_active_player_ui(screen_id); },
    set_active_player_ui_by_name: |name| { __engine_set_active_player_ui_by_name(name); },
    get_active_player_ui: || { __engine_get_active_player_ui() },
    clear_active_player_ui: || { __engine_clear_active_player_ui(); },
    set_graphics_texture_tier: |tier| { __engine_set_graphics_texture_tier(tier); },
    get_graphics_texture_tier: || { __engine_get_graphics_texture_tier() },
    set_reflection_tier: |tier| { __engine_set_reflection_tier(tier); },
    get_reflection_tier: || { __engine_get_reflection_tier() },
    set_rt_tier: |tier| { __engine_set_rt_tier(tier); },
    set_reflection_mode: |mode| { __engine_set_reflection_mode(mode); },
    set_shadow_tier: |tier| { __engine_set_shadow_tier(tier); },
    get_shadow_tier: || { __engine_get_shadow_tier() },
    get_reflection_mode: || { __engine_get_reflection_mode() },
    get_vsync: || { __engine_get_vsync() },
    get_taa: || { __engine_get_taa() },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
    play_aim_dir_x: || { __engine_play_aim_dir_x() },
    play_aim_dir_y: || { __engine_play_aim_dir_y() },
    play_aim_dir_z: || { __engine_play_aim_dir_z() },
    interact_target: || { __engine_interact_target() },
    interact_pressed: || { __engine_interact_pressed() },
    interact_distance: || { __engine_interact_distance() },
    set_interactable: |id, enabled| { __engine_set_interactable(id, enabled); },
    despawn_entity: |id| { __engine_despawn_entity(id); },
    add_particle_emitter: |id, material, x, y, z| { __engine_add_particle_emitter(id, material, x, y, z); },
    remove_particle_emitter: |id| { __engine_remove_particle_emitter(id); },
    has_particle_emitter: |id| { __engine_has_particle_emitter(id) },
    fire_projectile: |template_id, from_id, dir_x, dir_y, dir_z| { __engine_fire_projectile(template_id, from_id, dir_x, dir_y, dir_z); },
};
"#;

pub fn wrap_user_source(profile: ScriptEngineProfile, user_source: &str) -> String {
    format!("{}\n{}", api_preamble(profile), user_source)
}

/// Script controlador de una pantalla UI Menu: usa la API completa del motor.
pub fn wrap_ui_source(profile: ScriptEngineProfile, user_source: &str) -> String {
    wrap_user_source(profile, user_source)
}

pub fn scene_script_preamble(profile: ScriptEngineProfile) -> &'static str {
    match profile {
        ScriptEngineProfile::Engine3d => SCENE_SCRIPT_PREAMBLE_3D,
        ScriptEngineProfile::Engine2d => SCENE_SCRIPT_PREAMBLE_2D,
    }
}

const SCENE_SCRIPT_PREAMBLE_2D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
};
"#;

const SCENE_SCRIPT_PREAMBLE_3D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    set_vsync: |enabled| { __engine_set_vsync(enabled); },
    set_taa: |enabled| { __engine_set_taa(enabled); },
    set_camera_filter: |name, enabled| { __engine_set_camera_filter(name, enabled); },
    set_camera_filter_param: |name, value| { __engine_set_camera_filter_param(name, value); },
    set_camera_border_color: |r, g, b, a| { __engine_set_camera_border_color(r, g, b, a); },
    set_graphics_texture_tier: |tier| { __engine_set_graphics_texture_tier(tier); },
    get_graphics_texture_tier: || { __engine_get_graphics_texture_tier() },
    set_reflection_tier: |tier| { __engine_set_reflection_tier(tier); },
    get_reflection_tier: || { __engine_get_reflection_tier() },
    set_rt_tier: |tier| { __engine_set_rt_tier(tier); },
    set_reflection_mode: |mode| { __engine_set_reflection_mode(mode); },
    set_shadow_tier: |tier| { __engine_set_shadow_tier(tier); },
    get_shadow_tier: || { __engine_get_shadow_tier() },
    get_reflection_mode: || { __engine_get_reflection_mode() },
    get_vsync: || { __engine_get_vsync() },
    get_taa: || { __engine_get_taa() },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
};
"#;

pub fn wrap_scene_source(profile: ScriptEngineProfile, user_source: &str) -> String {
    format!("{}\n{}", scene_script_preamble(profile), user_source)
}

/// Candidato de autocompletado de la consola Rhai del editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleCompletionCandidate {
    /// Texto completo del candidato (p. ej. `engine.damage_life`).
    pub label: String,
    /// Último segmento (`damage_life`; en el namespace, el propio nombre).
    pub name: String,
    /// ¿Es función (clausura en el preámbulo)? Aceptarlo añade `(`.
    pub is_function: bool,
}

/// Catálogo de autocompletado para la consola Rhai, derivado de los mismos
/// preámbulos que el runtime envuelve en cada script (`wrap_ui_source` y
/// `wrap_scene_source`): el namespace de cada `let` de nivel superior (p. ej.
/// `engine`, sin paréntesis) y los miembros de su mapa `#{ ... }` (función si
/// el valor es una clausura `|args| { ... }`). Sin lista paralela: si el
/// preámbulo cambia, el catálogo cambia con él. Los natives internos
/// `__engine_*` no son candidatos (no se escriben en scripts).
#[must_use]
pub fn console_completion_candidates(
    profile: ScriptEngineProfile,
) -> Vec<ConsoleCompletionCandidate> {
    let mut out: Vec<ConsoleCompletionCandidate> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for preamble in [api_preamble(profile), scene_script_preamble(profile)] {
        let namespaces = parse_preamble_lets(preamble);
        for namespace in &namespaces {
            if seen.insert(namespace.clone()) {
                out.push(ConsoleCompletionCandidate {
                    label: namespace.clone(),
                    name: namespace.clone(),
                    is_function: false,
                });
            }
        }
        // El mapa de cada preámbulo cuelga del primer `let` (hoy, solo `engine`).
        let Some(namespace) = namespaces.first() else {
            continue;
        };
        for (member, is_function) in parse_engine_map_members(preamble) {
            let label = format!("{namespace}.{member}");
            if seen.insert(label.clone()) {
                out.push(ConsoleCompletionCandidate {
                    label,
                    name: member,
                    is_function,
                });
            }
        }
    }
    // Vida: natives globales por aridad (sin clave en el mapa, ver el
    // registro en `register_native_api`); se listan explícitamente para que
    // el catálogo siga mostrando los mismos nombres en ambos perfiles.
    for member in ["damage_life", "heal_life", "set_life", "life"] {
        let label = format!("engine.{member}");
        if seen.insert(label.clone()) {
            out.push(ConsoleCompletionCandidate {
                label,
                name: member.to_string(),
                is_function: true,
            });
        }
    }
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Nombres de los `let <nombre> =` de nivel superior (fuera de cualquier
/// mapa/clausura) del preámbulo, en orden de aparición.
fn parse_preamble_lets(preamble: &str) -> Vec<String> {
    let chars: Vec<char> = preamble.chars().collect();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && is_ident_start(c) => {
                let start = i;
                while i < chars.len() && is_ident_char(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                if word == "let" {
                    while i < chars.len() && chars[i].is_whitespace() {
                        i += 1;
                    }
                    let name_start = i;
                    while i < chars.len() && is_ident_char(chars[i]) {
                        i += 1;
                    }
                    if name_start < i {
                        out.push(chars[name_start..i].iter().collect());
                    }
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Miembros `(nombre, es_función)` del mapa `#{ ... }` del preámbulo: claves
/// de primer nivel seguidas de `:`; función si el valor abre con `|`.
fn parse_engine_map_members(preamble: &str) -> Vec<(String, bool)> {
    let chars: Vec<char> = preamble.chars().collect();
    let Some(map_start) = chars
        .windows(2)
        .position(|pair| pair[0] == '#' && pair[1] == '{')
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut depth = 1usize;
    let mut prev_significant = '{';
    let mut i = map_start + 2;
    while i < chars.len() && depth > 0 {
        let c = chars[i];
        if c == '{' {
            depth += 1;
            prev_significant = c;
            i += 1;
        } else if c == '}' {
            depth -= 1;
            prev_significant = c;
            i += 1;
        } else if depth == 1
            && is_ident_start(c)
            && (prev_significant == '{' || prev_significant == ',')
        {
            let start = i;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            let member: String = chars[start..i].iter().collect();
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j] == ':' {
                let mut k = j + 1;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                let is_function = k < chars.len() && chars[k] == '|';
                out.push((member, is_function));
                prev_significant = ':';
                i = j + 1;
            } else {
                prev_significant = chars[i - 1];
            }
        } else {
            if !c.is_whitespace() {
                prev_significant = c;
            }
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod completion_catalog_tests {
    use super::{ConsoleCompletionCandidate, ScriptEngineProfile, console_completion_candidates};

    fn find<'a>(
        catalog: &'a [ConsoleCompletionCandidate],
        label: &str,
    ) -> Option<&'a ConsoleCompletionCandidate> {
        catalog.iter().find(|candidate| candidate.label == label)
    }

    #[test]
    fn catalog_profiles_differ_by_their_exclusive_members() {
        let catalog3d = console_completion_candidates(ScriptEngineProfile::Engine3d);
        let catalog2d = console_completion_candidates(ScriptEngineProfile::Engine2d);

        // Solo-3D: filtros de cámara (preámbulo 3D) — ausente en 2D.
        let filter = find(&catalog3d, "engine.set_camera_filter").expect("3D camera filter");
        assert!(filter.is_function);
        assert_eq!(filter.name, "set_camera_filter");
        assert!(find(&catalog2d, "engine.set_camera_filter").is_none());

        // Solo-2D: control/mundo 2D — ausente en 3D.
        assert!(find(&catalog2d, "engine.move_control").is_some());
        assert!(find(&catalog2d, "engine.mouse_world_x").is_some());
        assert!(find(&catalog3d, "engine.move_control").is_none());
        assert!(find(&catalog3d, "engine.mouse_world_x").is_none());
    }

    #[test]
    fn catalog_matches_preamble_members_without_invented_names() {
        for (profile, expected_members) in [
            (ScriptEngineProfile::Engine2d, 42usize),
            (ScriptEngineProfile::Engine3d, 72usize),
        ] {
            let catalog = console_completion_candidates(profile);
            // Namespace `engine` primero y sin paréntesis.
            let namespace = catalog.first().expect("namespace");
            assert_eq!(namespace.label, "engine");
            assert_eq!(namespace.name, "engine");
            assert!(!namespace.is_function);

            let members: Vec<_> = catalog
                .iter()
                .filter(|candidate| candidate.label.contains('.'))
                .collect();
            assert_eq!(members.len(), expected_members, "profile {profile:?}");
            for member in &members {
                assert!(member.label.starts_with("engine."));
                assert_eq!(member.label.rsplit('.').next(), Some(member.name.as_str()));
                assert!(
                    member.is_function,
                    "{} es clausura en el preámbulo",
                    member.label
                );
            }
            // Vida en ambos perfiles; nada inventado.
            for label in [
                "engine.damage_life",
                "engine.heal_life",
                "engine.life",
                "engine.set_belt_active",
                "engine.set_inventory_active",
            ] {
                assert!(find(&catalog, label).is_some(), "missing {label}");
            }
            assert!(find(&catalog, "engine.nope").is_none());
            assert!(find(&catalog, "engine.teleport_home").is_none());
            // Sin duplicados (full + escena comparten preámbulo).
            let mut labels: Vec<_> = catalog.iter().map(|c| c.label.as_str()).collect();
            let total = labels.len();
            labels.sort_unstable();
            labels.dedup();
            assert_eq!(labels.len(), total);
        }
    }
}
