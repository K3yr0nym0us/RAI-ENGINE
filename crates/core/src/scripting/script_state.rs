//! Game state shared by every script of a play session (variables and
//! inventory) and the `engine.*` functions that reach it and the HUD.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rhai::{Dynamic, Engine, INT, ImmutableString, Map};

use super::api::ScriptApiContext;
use super::script_cmd::ScriptCmd;
use crate::player_ui::script_hud::HudTarget;

const MAX_VARIABLES: usize = 1024;
const MAX_ITEM_KINDS: usize = 256;

/// Cleared when play starts and stops; kept across scene changes.
#[derive(Debug, Clone, Default)]
pub struct GameState {
    variables: HashMap<String, Dynamic>,
    /// In the order the player got them.
    items: Vec<(String, u32)>,
    /// Most slots ever filled, so emptied ones are cleared.
    shown_slots: usize,
}

impl GameState {
    fn set_variable(&mut self, name: &str, value: Dynamic) {
        if self.variables.len() >= MAX_VARIABLES && !self.variables.contains_key(name) {
            log::warn!("[script] set_var: too many variables, '{name}' ignored");
            return;
        }
        self.variables.insert(name.to_string(), value);
    }

    fn item_count(&self, name: &str) -> u32 {
        self.items
            .iter()
            .find(|(item, _)| item == name)
            .map_or(0, |(_, count)| *count)
    }

    fn give(&mut self, name: &str, count: INT) -> bool {
        let Ok(count) = u32::try_from(count) else {
            return false;
        };
        if count == 0 || name.is_empty() {
            return false;
        }
        if let Some((_, held)) = self.items.iter_mut().find(|(item, _)| item == name) {
            *held = held.saturating_add(count);
        } else if self.items.len() < MAX_ITEM_KINDS {
            self.items.push((name.to_string(), count));
        } else {
            return false;
        }
        true
    }

    /// Takes nothing unless there are at least `count`.
    fn take(&mut self, name: &str, count: INT) -> bool {
        let Ok(count) = u32::try_from(count) else {
            return false;
        };
        let Some(index) = self.items.iter().position(|(item, _)| item == name) else {
            return false;
        };
        let held = self.items[index].1;
        if count == 0 || held < count {
            return false;
        }
        if held == count {
            self.items.remove(index);
        } else {
            self.items[index].1 = held - count;
        }
        true
    }

    /// One label per slot, blank for the ones that emptied.
    pub(super) fn slot_labels(&mut self) -> Vec<String> {
        self.shown_slots = self.shown_slots.max(self.items.len());
        let mut labels: Vec<String> = self
            .items
            .iter()
            .map(|(name, count)| match count {
                1 => name.clone(),
                _ => format!("{name} x{count}"),
            })
            .collect();
        labels.resize(self.shown_slots, String::new());
        labels
    }
}

fn lock(state: &Mutex<GameState>) -> MutexGuard<'_, GameState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives or takes items and, if something changed, asks the HUD to show them.
fn change_items(ctx: &ScriptApiContext, change: impl FnOnce(&mut GameState) -> bool) -> bool {
    let labels = {
        let mut state = lock(&ctx.game);
        if !change(&mut state) {
            return false;
        }
        state.slot_labels()
    };
    ctx.push(ScriptCmd::ShowInventory { labels });
    true
}

/// Registered as globals taking the `engine` map, so every script context has them.
pub(super) fn register_state_api(engine: &mut Engine, ctx: &ScriptApiContext) {
    let game = Arc::clone(&ctx.game);
    engine.register_fn(
        "set_var",
        move |_engine: Map, name: ImmutableString, value: Dynamic| {
            lock(&game).set_variable(&name, value.flatten());
        },
    );
    let game = Arc::clone(&ctx.game);
    engine.register_fn(
        "get_var",
        move |_engine: Map, name: ImmutableString| -> Dynamic {
            lock(&game)
                .variables
                .get(name.as_str())
                .cloned()
                .unwrap_or(Dynamic::UNIT)
        },
    );

    let c = ctx.clone();
    engine.register_fn("give_item", move |_engine: Map, name: ImmutableString| {
        change_items(&c, |state| state.give(&name, 1));
    });
    let c = ctx.clone();
    engine.register_fn(
        "give_item",
        move |_engine: Map, name: ImmutableString, count: INT| {
            change_items(&c, |state| state.give(&name, count));
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "take_item",
        move |_engine: Map, name: ImmutableString| -> bool {
            change_items(&c, |state| state.take(&name, 1))
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "take_item",
        move |_engine: Map, name: ImmutableString, count: INT| -> bool {
            change_items(&c, |state| state.take(&name, count))
        },
    );
    let game = Arc::clone(&ctx.game);
    engine.register_fn(
        "item_count",
        move |_engine: Map, name: ImmutableString| -> INT {
            INT::from(lock(&game).item_count(&name))
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "hud_set_text",
        move |_engine: Map, key: ImmutableString, text: Dynamic| {
            c.push(ScriptCmd::HudSetText {
                target: HudTarget::Key(key.into_owned()),
                text: text.to_string(),
            });
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "hud_set_text",
        move |_engine: Map, id: INT, text: Dynamic| {
            c.push(ScriptCmd::HudSetText {
                target: HudTarget::Id(u32::try_from(id).unwrap_or(0)),
                text: text.to_string(),
            });
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "hud_set_visible",
        move |_engine: Map, key: ImmutableString, visible: bool| {
            c.push(ScriptCmd::HudSetVisible {
                target: HudTarget::Key(key.into_owned()),
                visible,
            });
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "hud_set_visible",
        move |_engine: Map, id: INT, visible: bool| {
            c.push(ScriptCmd::HudSetVisible {
                target: HudTarget::Id(u32::try_from(id).unwrap_or(0)),
                visible,
            });
        },
    );
}
