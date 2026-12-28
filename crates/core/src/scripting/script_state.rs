//! Variables, inventory and the `engine.*` functions that reach them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rhai::{Dynamic, Engine, INT, ImmutableString, Map};

use super::api::ScriptApiContext;
use super::script_cmd::ScriptCmd;
use crate::player_ui::script_hud::{InventoryView, SlotView};

const MAX_VARIABLES: usize = 1024;
const MAX_ITEM_KINDS: usize = 256;

/// Highest belt or inventory slot a script can select or ask about.
const MAX_SLOT: INT = 256;

/// Cleared when play starts and stops; kept across scene changes.
#[derive(Debug, Clone, Default)]
pub struct GameState {
    variables: HashMap<String, Dynamic>,
    /// Slot `n` is `items[n - 1]`; an emptied slot stays where it was.
    /// The string is the stable item id.
    items: Vec<Option<(String, u32)>>,
    /// Picture of each item id: an image file.
    icons: HashMap<String, String>,
    /// Belt slot in use, 0 for empty hands. `None` until a script picks one.
    selected: Option<usize>,
}

impl GameState {
    fn set_variable(&mut self, name: &str, value: Dynamic) {
        if self.variables.len() >= MAX_VARIABLES && !self.variables.contains_key(name) {
            log::warn!("[script] set_var: too many variables, '{name}' ignored");
            return;
        }
        self.variables.insert(name.to_string(), value);
    }

    fn held(&mut self, item_id: &str) -> Option<&mut Option<(String, u32)>> {
        self.items
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|(item, _)| item == item_id))
    }

    fn item_count(&self, item_id: &str) -> u32 {
        self.items
            .iter()
            .flatten()
            .find(|(item, _)| item == item_id)
            .map_or(0, |(_, count)| *count)
    }

    /// Stable id of the item in slot `slot` (from 1), empty when there is none.
    fn slot_item(&self, slot: usize) -> &str {
        slot.checked_sub(1)
            .and_then(|index| self.items.get(index))
            .and_then(Option::as_ref)
            .map_or("", |(item, _)| item)
    }

    /// Stacks on the same item, or fills the lowest free slot.
    fn give(&mut self, item_id: &str, count: INT) -> bool {
        let Ok(count) = u32::try_from(count) else {
            return false;
        };
        if count == 0 || item_id.is_empty() {
            return false;
        }
        if let Some(Some((_, held))) = self.held(item_id) {
            *held = held.saturating_add(count);
        } else if let Some(free) = self.items.iter_mut().find(|slot| slot.is_none()) {
            *free = Some((item_id.to_string(), count));
        } else if self.items.len() < MAX_ITEM_KINDS {
            self.items.push(Some((item_id.to_string(), count)));
        } else {
            return false;
        }
        true
    }

    /// Moves the content of slot `from` to slot `to`, swapping when both are taken.
    fn move_item(&mut self, from: INT, to: INT) -> bool {
        if !(1..=MAX_SLOT).contains(&from) || !(1..=MAX_SLOT).contains(&to) || from == to {
            return false;
        }
        let (Ok(from), Ok(to)) = (usize::try_from(from - 1), usize::try_from(to - 1)) else {
            return false;
        };
        if self.items.get(from).is_none_or(Option::is_none) {
            return false;
        }
        if to >= self.items.len() {
            self.items.resize(to + 1, None);
        }
        self.items.swap(from, to);
        true
    }

    /// Takes nothing unless there are at least `count`.
    fn take(&mut self, item_id: &str, count: INT) -> bool {
        let Ok(count) = u32::try_from(count) else {
            return false;
        };
        let Some(slot) = self.held(item_id) else {
            return false;
        };
        let Some((_, held)) = slot else {
            return false;
        };
        if count == 0 || *held < count {
            return false;
        }
        *held -= count;
        if *held == 0 {
            *slot = None;
        }
        true
    }

    fn select(&mut self, slot: INT) -> bool {
        if !(0..=MAX_SLOT).contains(&slot) {
            return false;
        }
        let slot = usize::try_from(slot).ok();
        let changed = self.selected != slot;
        self.selected = slot;
        changed
    }

    pub(super) fn set_icon(&mut self, item_id: &str, image: &str) -> bool {
        if item_id.is_empty()
            || (self.icons.len() >= MAX_ITEM_KINDS && !self.icons.contains_key(item_id))
        {
            return false;
        }
        self.icons
            .insert(item_id.to_string(), image.to_string())
            .as_deref()
            != Some(image)
    }

    /// What the HUD slots show. A slot with a picture only writes the amount.
    /// `names` maps item ids to their display names.
    pub(super) fn inventory_view(&self, names: &HashMap<String, String>) -> InventoryView {
        let slots = self
            .items
            .iter()
            .map(|slot| {
                let Some((item_id, count)) = slot else {
                    return SlotView::default();
                };
                let icon = self
                    .icons
                    .get(item_id)
                    .filter(|path| !path.is_empty())
                    .cloned();
                let display = names.get(item_id).map_or(item_id.as_str(), String::as_str);
                let label = match (&icon, count) {
                    (Some(_), 1) => String::new(),
                    (Some(_), _) => format!("x{count}"),
                    (None, 1) => display.to_string(),
                    (None, _) => format!("{display} x{count}"),
                };
                SlotView { label, icon }
            })
            .collect();
        InventoryView {
            slots,
            selected: self.selected,
        }
    }
}

fn lock(state: &Mutex<GameState>) -> MutexGuard<'_, GameState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn item_names(ctx: &ScriptApiContext) -> HashMap<String, String> {
    ctx.item_names
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Changes the state and, if something did change, asks the HUD to show it.
fn change_items(ctx: &ScriptApiContext, change: impl FnOnce(&mut GameState) -> bool) -> bool {
    let view = {
        let mut state = lock(&ctx.game);
        if !change(&mut state) {
            return false;
        }
        state.inventory_view(&item_names(ctx))
    };
    ctx.push(ScriptCmd::ShowInventory { view });
    true
}

/// Rejects item ids that are not registered by the project.
fn known_item(ctx: &ScriptApiContext, function: &str, item_id: &str) -> bool {
    let known = ctx
        .item_names
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains_key(item_id);
    if !known {
        log::warn!("[script] {function}: objeto desconocido '{item_id}'");
    }
    known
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
    engine.register_fn(
        "give_item",
        move |_engine: Map, item_id: ImmutableString| {
            if known_item(&c, "give_item", &item_id) {
                change_items(&c, |state| state.give(&item_id, 1));
            }
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "give_item",
        move |_engine: Map, item_id: ImmutableString, count: INT| {
            if known_item(&c, "give_item", &item_id) {
                change_items(&c, |state| state.give(&item_id, count));
            }
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "take_item",
        move |_engine: Map, item_id: ImmutableString| -> bool {
            known_item(&c, "take_item", &item_id)
                && change_items(&c, |state| state.take(&item_id, 1))
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "take_item",
        move |_engine: Map, item_id: ImmutableString, count: INT| -> bool {
            known_item(&c, "take_item", &item_id)
                && change_items(&c, |state| state.take(&item_id, count))
        },
    );
    let game = Arc::clone(&ctx.game);
    engine.register_fn(
        "item_count",
        move |_engine: Map, item_id: ImmutableString| -> INT {
            INT::from(lock(&game).item_count(&item_id))
        },
    );

    let c = ctx.clone();
    engine.register_fn("move_item", move |_engine: Map, from: INT, to: INT| {
        change_items(&c, |state| state.move_item(from, to));
    });
    let c = ctx.clone();
    engine.register_fn("select_slot", move |_engine: Map, slot: INT| {
        change_items(&c, |state| state.select(slot));
    });
    let game = Arc::clone(&ctx.game);
    engine.register_fn("selected_slot", move |_engine: Map| -> INT {
        lock(&game)
            .selected
            .and_then(|slot| INT::try_from(slot).ok())
            .unwrap_or(0)
    });
    let game = Arc::clone(&ctx.game);
    engine.register_fn("selected_item", move |_engine: Map| -> String {
        let state = lock(&game);
        state.slot_item(state.selected.unwrap_or(0)).to_string()
    });
    let game = Arc::clone(&ctx.game);
    engine.register_fn("slot_item", move |_engine: Map, slot: INT| -> String {
        lock(&game)
            .slot_item(usize::try_from(slot).unwrap_or(0))
            .to_string()
    });
    let c = ctx.clone();
    engine.register_fn(
        "set_item_icon",
        move |_engine: Map, item_id: ImmutableString, image: ImmutableString| {
            if known_item(&c, "set_item_icon", &item_id) {
                change_items(&c, |state| state.set_icon(&item_id, &image));
            }
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "set_item_icon",
        move |_engine: Map, item_id: ImmutableString, entity: INT| {
            if !known_item(&c, "set_item_icon", &item_id) {
                return;
            }
            // Only the engine knows which model an entity uses.
            if let Ok(entity) = u32::try_from(entity) {
                c.push(ScriptCmd::SetItemIconFromEntity {
                    item_id: item_id.into_owned(),
                    entity,
                });
            }
        },
    );

    let c = ctx.clone();
    engine.register_fn(
        "hud_set_text",
        move |_engine: Map, id: i64, text: Dynamic| {
            c.push(ScriptCmd::HudSetText {
                id: u32::try_from(id).unwrap_or(0),
                text: text.to_string(),
            });
        },
    );
    let c = ctx.clone();
    engine.register_fn(
        "hud_set_visible",
        move |_engine: Map, id: i64, visible: bool| {
            c.push(ScriptCmd::HudSetVisible {
                id: u32::try_from(id).unwrap_or(0),
                visible,
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> HashMap<String, String> {
        HashMap::from([
            ("a".to_string(), "Apple".to_string()),
            ("b".to_string(), "Banana".to_string()),
            ("c".to_string(), "Cherry".to_string()),
        ])
    }

    fn slots(state: &GameState) -> Vec<&str> {
        (1..=state.items.len())
            .map(|n| state.slot_item(n))
            .collect()
    }

    #[test]
    fn items_fill_the_lowest_free_slot_and_stack_by_id() {
        let mut state = GameState::default();
        assert!(state.give("a", 1) && state.give("b", 2) && state.give("c", 1));
        assert!(state.take("b", 2));
        assert_eq!(slots(&state), ["a", "", "c"]);
        assert!(state.give("d", 1) && state.give("a", 4));
        assert_eq!(slots(&state), ["a", "d", "c"]);
        assert_eq!(state.item_count("a"), 5);
    }

    #[test]
    fn moving_swaps_or_fills_and_the_selected_slot_follows_its_content() {
        let mut state = GameState::default();
        state.give("a", 1);
        state.give("b", 1);
        assert!(state.select(1));
        assert!(!state.select(1));
        assert!(state.move_item(1, 2), "swap");
        assert_eq!(state.slot_item(1), "b");
        assert!(state.move_item(2, 9), "to an empty slot past the end");
        assert_eq!(state.slot_item(9), "a");
        assert_eq!(state.slot_item(2), "");
        for (from, to) in [(0, 1), (1, 0), (1, 1), (10, 256), (257, 1)] {
            assert!(!state.move_item(from, to), "{from} -> {to}");
        }
        assert!(!state.move_item(2, 1), "an empty slot does not move");
    }

    #[test]
    fn a_slot_with_a_picture_only_writes_the_amount() {
        let mut state = GameState::default();
        state.give("a", 1);
        assert!(state.set_icon("a", "icon.png"));
        let view = state.inventory_view(&names());
        assert_eq!(view.slots[0].label, "");
        assert_eq!(view.slots[0].icon.as_deref(), Some("icon.png"));
        state.give("a", 2);
        let view = state.inventory_view(&names());
        assert_eq!(view.slots[0].label, "x3");
        let plain = GameState::default();
        let mut plain = plain;
        plain.give("a", 2);
        let view = plain.inventory_view(&names());
        assert_eq!(view.slots[0].label, "Apple x2");
    }
}
