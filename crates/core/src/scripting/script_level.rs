//! `engine.*` functions that move the player around a level, restart it or load
//! another one (3D).

use rhai::{Dynamic, Engine, INT, Map};

use super::api::ScriptApiContext;
use super::script_cmd::ScriptCmd;

fn number(value: &Dynamic) -> Option<f32> {
    value
        .as_float()
        .ok()
        .or_else(|| value.as_int().ok().map(|v| v as f64))
        .map(|v| v as f32)
}

/// Registered as globals taking the `engine` map, so every script context has them.
pub(super) fn register_level_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    let c = ctx.clone();
    engine.register_fn(
        "teleport",
        move |_engine: Map, id: INT, x: Dynamic, y: Dynamic, z: Dynamic| match (
            u32::try_from(id),
            number(&x),
            number(&y),
            number(&z),
        ) {
            (Ok(id), Some(x), Some(y), Some(z)) => c.push(ScriptCmd::Teleport {
                id,
                position: [x, y, z],
            }),
            _ => log::warn!("[script] teleport: argumentos no válidos"),
        },
    );
    let c = ctx.clone();
    engine.register_fn("load_scene", move |_engine: Map, id: INT| {
        if let Ok(scene_id) = u32::try_from(id) {
            c.push(ScriptCmd::LoadScene { scene_id });
        } else {
            log::warn!("[script] load_scene: id no v�lido: {id}");
        }
    });
    let c = ctx.clone();
    engine.register_fn("restart_level", move |_engine: Map| {
        c.push(ScriptCmd::RestartLevel);
    });
}
