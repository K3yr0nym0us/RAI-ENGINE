//! `engine.add_particle_emitter`, `set_particle_emitter`, `get_particle_emitter`
//! and the id queries (3D). Bad arguments are logged and ignored.

use rhai::{Dynamic, Engine, Map};

use crate::scripting::script_cmd::{ParticleEmitterPatch, ScriptCmd};

use super::context::ScriptApiContext;

fn number(value: &Dynamic) -> Option<f32> {
    value
        .as_float()
        .ok()
        .or_else(|| value.as_int().ok().map(|n| n as f64))
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
}

fn emitter_id(value: &Dynamic) -> Option<u64> {
    if let Ok(id) = value.as_int() {
        return u64::try_from(id).ok();
    }
    let id = value.as_float().ok()?;
    (id.is_finite() && id >= 0.0 && id.fract() == 0.0 && id <= u64::MAX as f64).then_some(id as u64)
}

fn numbers<const N: usize>(value: &Dynamic) -> Option<[f32; N]> {
    let array = value.as_array_ref().ok()?;
    if array.len() < N {
        return None;
    }
    let mut out = [0.0_f32; N];
    for (slot, item) in out.iter_mut().zip(array.iter()) {
        *slot = number(item)?;
    }
    Some(out)
}

fn color(value: &Dynamic) -> Option<[f32; 3]> {
    let array = value.as_array_ref().ok()?;
    if array.len() < 3 {
        return None;
    }
    let mut rgb = [0.0_f32; 3];
    for (slot, item) in rgb.iter_mut().zip(array.iter()) {
        *slot = number(item)?.clamp(0.0, 1.0);
    }
    Some(rgb)
}

fn put_number(value: &Dynamic, min: f32, max: f32, slot: &mut Option<f32>) -> bool {
    match number(value) {
        Some(n) => {
            *slot = Some(n.clamp(min, max));
            true
        }
        None => false,
    }
}

fn parse_int(value: &Dynamic, min: f32, max: f32) -> Option<u32> {
    let n = number(value)?.clamp(min, max);
    Some(n as u32)
}

fn warn(ctx: &ScriptApiContext, function: &str, what: &str) {
    ctx.push(ScriptCmd::Log {
        message: format!("engine.{function}: {what}; ignorado"),
    });
}

/// Reads the known keys of a Rhai settings map; unknown or bad keys are skipped
/// with a warning and the rest still apply.
fn parse_patch(ctx: &ScriptApiContext, function: &str, settings: &Map) -> ParticleEmitterPatch {
    let mut patch = ParticleEmitterPatch::default();
    for (key, value) in settings {
        let name = key.as_str();
        let valid = match name {
            "enabled" => value.as_bool().map(|v| patch.enabled = Some(v)).is_ok(),
            "position" => match numbers::<3>(value) {
                Some(v) => {
                    patch.position = Some(v);
                    true
                }
                None => false,
            },
            "radius" => put_number(value, 0.0, f32::INFINITY, &mut patch.radius),
            "rate" => put_number(value, 0.0, f32::INFINITY, &mut patch.rate),
            "max_particles" => match parse_int(value, 64.0, 32_768.0) {
                Some(v) => {
                    patch.max_particles = Some(v);
                    true
                }
                None => false,
            },
            "velocity" => match numbers::<3>(value) {
                Some(v) => {
                    patch.velocity = Some(v);
                    true
                }
                None => false,
            },
            "spread" => put_number(value, 0.0, f32::INFINITY, &mut patch.spread),
            "size" => put_number(value, 0.0, f32::INFINITY, &mut patch.size),
            "size_variation" => put_number(value, 0.0, f32::INFINITY, &mut patch.size_variation),
            "life" => put_number(value, 0.05, f32::INFINITY, &mut patch.life),
            "life_variation" => put_number(value, 0.0, f32::INFINITY, &mut patch.life_variation),
            "gravity" => put_number(value, f32::NEG_INFINITY, f32::INFINITY, &mut patch.gravity),
            "drag" => put_number(value, 0.0, f32::INFINITY, &mut patch.drag),
            "turbulence" => put_number(
                value,
                f32::NEG_INFINITY,
                f32::INFINITY,
                &mut patch.turbulence,
            ),
            "cohesion" => put_number(value, 0.0, 1.0, &mut patch.cohesion),
            "ground_y" => put_number(value, f32::NEG_INFINITY, f32::INFINITY, &mut patch.ground_y),
            "spin" => put_number(value, f32::NEG_INFINITY, f32::INFINITY, &mut patch.spin),
            "wind" => match numbers::<2>(value) {
                Some(v) => {
                    patch.wind = Some(v);
                    true
                }
                None => false,
            },
            "billboard" => match parse_int(value, 0.0, 2.0) {
                Some(v) => {
                    patch.billboard = Some(v);
                    true
                }
                None => false,
            },
            "intensity" => put_number(value, 0.0, 20.0, &mut patch.intensity),
            "soft" => value.as_bool().map(|v| patch.soft = Some(v)).is_ok(),
            "softness" => put_number(value, 0.0, f32::INFINITY, &mut patch.softness),
            "ground_collision" => value
                .as_bool()
                .map(|v| patch.ground_collision = Some(v))
                .is_ok(),
            "accumulate" => value.as_bool().map(|v| patch.accumulate = Some(v)).is_ok(),
            "splash" => value.as_bool().map(|v| patch.splash = Some(v)).is_ok(),
            "bounciness" => put_number(value, 0.0, f32::INFINITY, &mut patch.bounciness),
            "friction" => put_number(value, 0.0, 1.0, &mut patch.friction),
            "size_end" => put_number(value, 0.0, f32::INFINITY, &mut patch.size_end),
            "stretch" => put_number(value, 0.0, f32::INFINITY, &mut patch.stretch),
            "color" => match color(value) {
                Some(v) => {
                    patch.color = Some(v);
                    true
                }
                None => false,
            },
            "range" => put_number(value, 0.5, 60.0, &mut patch.range),
            "cast_shadows" => value
                .as_bool()
                .map(|v| patch.cast_shadows = Some(v))
                .is_ok(),
            "light_enabled" => value
                .as_bool()
                .map(|v| patch.light_enabled = Some(v))
                .is_ok(),
            "flicker" => put_number(value, 0.0, 1.0, &mut patch.flicker),
            _ => {
                warn(ctx, function, &format!("ajuste '{name}' desconocido"));
                continue;
            }
        };
        if !valid {
            warn(ctx, function, &format!("ajuste '{name}' no válido"));
        }
    }
    patch
}

fn patch_into_map(
    map: &mut serde_json::Map<String, serde_json::Value>,
    patch: &ParticleEmitterPatch,
) {
    macro_rules! put {
        ($key:literal, $field:ident) => {
            if let Some(value) = patch.$field {
                map.insert($key.to_string(), serde_json::json!(value));
            }
        };
    }
    put!("enabled", enabled);
    put!("position", position);
    put!("radius", radius);
    put!("rate", rate);
    put!("max_particles", max_particles);
    put!("velocity", velocity);
    put!("spread", spread);
    put!("size", size);
    put!("size_variation", size_variation);
    put!("life", life);
    put!("life_variation", life_variation);
    put!("gravity", gravity);
    put!("drag", drag);
    put!("turbulence", turbulence);
    put!("cohesion", cohesion);
    put!("ground_y", ground_y);
    put!("spin", spin);
    put!("wind", wind);
    put!("billboard", billboard);
    put!("intensity", intensity);
    put!("soft", soft);
    put!("softness", softness);
    put!("ground_collision", ground_collision);
    put!("accumulate", accumulate);
    put!("splash", splash);
    put!("bounciness", bounciness);
    put!("friction", friction);
    put!("size_end", size_end);
    put!("stretch", stretch);
    put!("color", color);
    put!("range", range);
    put!("cast_shadows", cast_shadows);
    put!("light_enabled", light_enabled);
    put!("flicker", flicker);
}

fn remember_added_emitter(
    ctx: &ScriptApiContext,
    id: u64,
    material: &str,
    position: [f32; 3],
    patch: Option<&ParticleEmitterPatch>,
) {
    let base = ctx
        .particle_emitter_defaults
        .lock()
        .ok()
        .and_then(|defaults| defaults.get(material).cloned());
    let mut map = match base {
        Some(serde_json::Value::Object(map)) => map,
        _ => {
            let mut map = serde_json::Map::new();
            map.insert("enabled".to_string(), serde_json::json!(true));
            map.insert("material".to_string(), serde_json::json!(material));
            map.insert("position".to_string(), serde_json::json!(position));
            map
        }
    };
    map.insert("material".to_string(), serde_json::json!(material));
    map.insert("position".to_string(), serde_json::json!(position));
    if let Some(patch) = patch {
        patch_into_map(&mut map, patch);
    }
    if let Ok(mut params) = ctx.particle_emitter_params.lock() {
        params.insert(id, serde_json::Value::Object(map));
    }
    if let Ok(mut ids) = ctx.particle_emitters.lock() {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
}

fn remember_patched_emitter(ctx: &ScriptApiContext, id: u64, patch: &ParticleEmitterPatch) {
    if let Ok(mut params) = ctx.particle_emitter_params.lock() {
        if let Some(serde_json::Value::Object(map)) = params.get_mut(&id) {
            patch_into_map(map, patch);
        }
    }
}

fn forget_emitter(ctx: &ScriptApiContext, id: u64) {
    if let Ok(mut params) = ctx.particle_emitter_params.lock() {
        params.remove(&id);
    }
    if let Ok(mut ids) = ctx.particle_emitters.lock() {
        ids.retain(|&existing| existing != id);
    }
}

fn json_to_dynamic(value: &serde_json::Value) -> Dynamic {
    match value {
        serde_json::Value::Null => Dynamic::UNIT,
        serde_json::Value::Bool(flag) => Dynamic::from(*flag),
        serde_json::Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                Dynamic::from(int)
            } else {
                Dynamic::from(number.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(text) => Dynamic::from(text.clone()),
        serde_json::Value::Array(items) => {
            let array: rhai::Array = items.iter().map(json_to_dynamic).collect();
            Dynamic::from_array(array)
        }
        serde_json::Value::Object(map) => {
            let mut out = Map::new();
            for (key, value) in map {
                out.insert(key.as_str().into(), json_to_dynamic(value));
            }
            Dynamic::from_map(out)
        }
    }
}

pub(super) fn register_particle_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    let c = ctx.clone();
    engine.register_fn("__engine_remove_particle_emitter", move |id: i64| {
        if id < 0 {
            warn(&c, "remove_particle_emitter", "id no válido");
        } else {
            c.push(ScriptCmd::RemoveParticleEmitter { id: id as u64 });
            forget_emitter(&c, id as u64);
        }
    });

    let emitter_ctx = ctx.particle_emitters.clone();
    engine.register_fn("__engine_has_particle_emitter", move |id: i64| {
        id >= 0
            && emitter_ctx
                .lock()
                .map(|ids| ids.contains(&(id as u64)))
                .unwrap_or(false)
    });

    // Global natives called as `engine.add_particle_emitter(...)`: a map key
    // closure has a fixed arity, so the map omits it and Rhai dispatches the
    // method call to these overloads with the `engine` map as first argument.
    let c = ctx.clone();
    engine.register_fn(
        "add_particle_emitter",
        move |_engine: Map, id: Dynamic, material: String, x: Dynamic, y: Dynamic, z: Dynamic| {
            let (Some(id), (Some(x), Some(y), Some(z))) =
                (emitter_id(&id), (number(&x), number(&y), number(&z)))
            else {
                return warn(&c, "add_particle_emitter", "argumentos no válidos");
            };
            remember_added_emitter(&c, id, &material, [x, y, z], None);
            c.push(ScriptCmd::AddParticleEmitter {
                id,
                material,
                position: [x, y, z],
                config: None,
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "add_particle_emitter",
        move |_engine: Map,
              id: Dynamic,
              material: String,
              x: Dynamic,
              y: Dynamic,
              z: Dynamic,
              settings: Map| {
            let (Some(id), (Some(x), Some(y), Some(z))) =
                (emitter_id(&id), (number(&x), number(&y), number(&z)))
            else {
                return warn(&c, "add_particle_emitter", "argumentos no válidos");
            };
            let patch = parse_patch(&c, "add_particle_emitter", &settings);
            let position = patch.position.unwrap_or([x, y, z]);
            remember_added_emitter(&c, id, &material, position, Some(&patch));
            c.push(ScriptCmd::AddParticleEmitter {
                id,
                material,
                position,
                config: Some(patch),
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "add_particle_emitter",
        move |_engine: Map, id: Dynamic, material: String, settings: Map| {
            let Some(id) = emitter_id(&id) else {
                return warn(&c, "add_particle_emitter", "id no válido");
            };
            let patch = parse_patch(&c, "add_particle_emitter", &settings);
            let position = patch.position.unwrap_or([0.0; 3]);
            remember_added_emitter(&c, id, &material, position, Some(&patch));
            c.push(ScriptCmd::AddParticleEmitter {
                id,
                material,
                position,
                config: Some(patch),
            });
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "__engine_set_particle_emitter",
        move |id: Dynamic, settings: Map| {
            let Some(id) = emitter_id(&id) else {
                return warn(&c, "set_particle_emitter", "id no válido");
            };
            let patch = parse_patch(&c, "set_particle_emitter", &settings);
            if patch != ParticleEmitterPatch::default() {
                remember_patched_emitter(&c, id, &patch);
                c.push(ScriptCmd::SetParticleEmitter { id, patch });
            }
        },
    );

    let params = ctx.particle_emitter_params.clone();
    engine.register_fn("__engine_get_particle_emitter", move |id: Dynamic| {
        let Some(id) = emitter_id(&id) else {
            return Dynamic::UNIT;
        };
        params
            .lock()
            .ok()
            .and_then(|map| map.get(&id).cloned())
            .map(|value| json_to_dynamic(&value))
            .unwrap_or(Dynamic::UNIT)
    });
}
