//! `engine.*` natives that change how entities are shown and carried (3D), and
//! the key readers (2D and 3D). Bad arguments are logged and ignored.

use rhai::{Dynamic, Engine, ImmutableString, Map};

use crate::scripting::script_cmd::ScriptCmd;

use super::context::ScriptApiContext;

/// Limits of `engine.set_projectile`.
const MAX_PROJECTILE_SPEED: f32 = 500.0;
const MIN_PROJECTILE_LIFETIME_S: f32 = 0.05;
const MAX_PROJECTILE_LIFETIME_S: f32 = 60.0;

/// Any finite script number, integer or decimal.
fn number(value: &Dynamic) -> Option<f32> {
    value
        .as_float()
        .ok()
        .or_else(|| value.as_int().ok().map(|n| n as f64))
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
}

/// Entity ids are positive 32-bit integers; `find_entity` returns -1 on a miss.
fn entity_id(value: &Dynamic) -> Option<u32> {
    value
        .as_int()
        .ok()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&id| id != 0)
}

fn reject(ctx: &ScriptApiContext, function: &str, what: &str) {
    ctx.push(ScriptCmd::Log {
        message: format!("engine.{function}: {what}; ignorado"),
    });
}

pub(super) fn register_entity_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    let c = ctx.clone();
    engine.register_fn(
        "__engine_set_rotation",
        move |id: Dynamic, yaw: Dynamic, pitch: Dynamic, roll: Dynamic| {
            let (Some(id), Some(yaw), Some(pitch), Some(roll)) =
                (entity_id(&id), number(&yaw), number(&pitch), number(&roll))
            else {
                return reject(&c, "set_rotation", "id o ángulo no válido");
            };
            c.push(ScriptCmd::SetRotation {
                id,
                yaw,
                pitch,
                roll,
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "__engine_attach",
        move |id: Dynamic, parent: Dynamic, socket: ImmutableString| {
            let (Some(id), Some(parent)) = (entity_id(&id), entity_id(&parent)) else {
                return reject(&c, "attach", "id no válido");
            };
            c.push(ScriptCmd::Attach {
                id,
                parent,
                socket: socket.trim().to_string(),
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn("__engine_detach", move |id: Dynamic| match entity_id(&id) {
        Some(id) => c.push(ScriptCmd::Detach { id }),
        None => reject(&c, "detach", "id no válido"),
    });

    let c = ctx.clone();
    engine.register_fn(
        "__engine_set_visible",
        move |id: Dynamic, visible: bool| match entity_id(&id) {
            Some(id) => c.push(ScriptCmd::SetVisible { id, visible }),
            None => reject(&c, "set_visible", "id no válido"),
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "__engine_set_attach_tilt",
        move |id: Dynamic, pitch: Dynamic| match (entity_id(&id), number(&pitch)) {
            (Some(id), Some(pitch)) => c.push(ScriptCmd::SetAttachTilt { id, pitch }),
            _ => reject(&c, "set_attach_tilt", "argumentos no válidos"),
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "__engine_fire_projectile_at",
        move |template_id: Dynamic,
              from_id: Dynamic,
              x: Dynamic,
              y: Dynamic,
              z: Dynamic,
              dir_x: Dynamic,
              dir_y: Dynamic,
              dir_z: Dynamic| {
            let values = [x, y, z, dir_x, dir_y, dir_z].map(|value| number(&value));
            let (Some(template_id), [Some(x), Some(y), Some(z), Some(dx), Some(dy), Some(dz)]) =
                (entity_id(&template_id), values)
            else {
                return reject(&c, "fire_projectile_at", "argumentos no válidos");
            };
            c.push(ScriptCmd::FireProjectile {
                template_id,
                from_id: entity_id(&from_id).unwrap_or(0),
                dir_x: dx,
                dir_y: dy,
                dir_z: dz,
                origin: Some([x, y, z]),
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "__engine_set_projectile",
        move |id: Dynamic, settings: Map| {
            let Some(id) = entity_id(&id) else {
                return reject(&c, "set_projectile", "id no válido");
            };
            let mut speed = None;
            let mut lifetime_s = None;
            for (key, value) in &settings {
                match (key.as_str(), number(value)) {
                    ("speed", Some(n)) => speed = Some(n.clamp(0.0, MAX_PROJECTILE_SPEED)),
                    ("lifetime", Some(n)) => {
                        lifetime_s =
                            Some(n.clamp(MIN_PROJECTILE_LIFETIME_S, MAX_PROJECTILE_LIFETIME_S));
                    }
                    _ => reject(&c, "set_projectile", &format!("ajuste '{key}' no válido")),
                }
            }
            if speed.is_some() || lifetime_s.is_some() {
                c.push(ScriptCmd::SetProjectile {
                    id,
                    speed,
                    lifetime_s,
                });
            }
        },
    );
}

pub(super) fn register_input_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    let input = ctx.play_input.clone();
    engine.register_fn("__engine_key_pressed", move |name: ImmutableString| {
        let name = name.trim();
        input.lock().is_ok_and(|g| {
            g.pressed_keys
                .iter()
                .any(|key| key.eq_ignore_ascii_case(name))
        })
    });
}
