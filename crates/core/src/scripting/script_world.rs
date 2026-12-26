//! What scripts can look up about other entities, and the `engine.*` readers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use rhai::{Dynamic, Engine, INT, ImmutableString, Map};

/// Entity names and positions, published by the engine before scripts run.
#[derive(Debug, Default)]
pub struct ScriptWorld {
    names: HashMap<String, u32>,
    positions: HashMap<u32, [f32; 3]>,
    player: Option<u32>,
}

impl ScriptWorld {
    /// Adds an entity. The first one keeps a repeated name.
    pub fn add(&mut self, id: u32, name: Option<&str>, position: [f32; 3]) {
        if let Some(name) = name {
            self.names.entry(name.to_string()).or_insert(id);
        }
        self.positions.insert(id, position);
    }

    pub fn set_player(&mut self, id: Option<u32>) {
        self.player = id;
    }
}

fn position_of(world: &Mutex<ScriptWorld>, id: INT) -> Dynamic {
    let world = world.lock().unwrap_or_else(PoisonError::into_inner);
    let Some([x, y, z]) = u32::try_from(id)
        .ok()
        .and_then(|id| world.positions.get(&id))
    else {
        return Dynamic::UNIT;
    };
    let mut map = Map::new();
    map.insert("x".into(), Dynamic::from(f64::from(*x)));
    map.insert("y".into(), Dynamic::from(f64::from(*y)));
    map.insert("z".into(), Dynamic::from(f64::from(*z)));
    Dynamic::from_map(map)
}

/// Registered as globals taking the `engine` map, so every script context has them.
pub(super) fn register_world_api(engine: &mut Engine, world: &Arc<Mutex<ScriptWorld>>) {
    let names = Arc::clone(world);
    engine.register_fn(
        "find_entity",
        move |_engine: Map, name: ImmutableString| -> INT {
            let world = names.lock().unwrap_or_else(PoisonError::into_inner);
            world
                .names
                .get(name.as_str())
                .map_or(-1, |&id| INT::from(id))
        },
    );
    let player = Arc::clone(world);
    engine.register_fn("player_id", move |_engine: Map| -> INT {
        let world = player.lock().unwrap_or_else(PoisonError::into_inner);
        world.player.map_or(-1, INT::from)
    });
    let positions = Arc::clone(world);
    engine.register_fn("get_position", move |_engine: Map, id: INT| -> Dynamic {
        position_of(&positions, id)
    });
    // `interact_target()` returns a float.
    let positions = Arc::clone(world);
    engine.register_fn("get_position", move |_engine: Map, id: f64| -> Dynamic {
        position_of(&positions, id as INT)
    });
}
