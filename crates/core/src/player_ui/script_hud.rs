//! HUD changes requested by scripts, shared by both engines: text, visibility
//! and the inventory shown in the `slot_N` / `belt_N` slots.

use std::collections::HashMap;

use super::templates::{SLOT_BORDER, SLOT_BORDER_SELECTED, SLOT_BORDER_WEIGHT};
use super::{PlayerUiButton, PlayerUiImage, PlayerUiTextBox};
use crate::i18n::TextValue;

type Screens<T> = HashMap<String, Vec<T>>;

/// Runtime HUD state of one play session. Text boxes and images have no
/// visibility flag, so hiding one parks it here.
#[derive(Default)]
pub struct ScriptHud {
    hidden_texts: Vec<(String, PlayerUiTextBox)>,
    hidden_images: Vec<(String, PlayerUiImage)>,
    backup: Option<Backup>,
}

struct Backup {
    buttons: Screens<PlayerUiButton>,
    texts: Screens<PlayerUiTextBox>,
    images: Screens<PlayerUiImage>,
}

impl ScriptHud {
    /// Forgets the hidden elements and keeps a copy to restore at stop.
    pub fn begin_play(
        &mut self,
        buttons: &Screens<PlayerUiButton>,
        texts: &Screens<PlayerUiTextBox>,
        images: &Screens<PlayerUiImage>,
    ) {
        *self = Self {
            backup: Some(Backup {
                buttons: buttons.clone(),
                texts: texts.clone(),
                images: images.clone(),
            }),
            ..Self::default()
        };
    }

    /// Puts the HUD back as it was when play started.
    pub fn end_play(
        &mut self,
        buttons: &mut Screens<PlayerUiButton>,
        texts: &mut Screens<PlayerUiTextBox>,
        images: &mut Screens<PlayerUiImage>,
    ) {
        if let Some(backup) = std::mem::take(self).backup {
            *buttons = backup.buttons;
            *texts = backup.texts;
            *images = backup.images;
        }
    }

    /// Returns whether anything changed.
    pub fn set_text(
        &mut self,
        buttons: &mut Screens<PlayerUiButton>,
        texts: &mut Screens<PlayerUiTextBox>,
        target: u32,
        text: &str,
    ) -> bool {
        let value = TextValue::literal(text);
        let mut changed = false;
        for button in buttons.values_mut().flatten() {
            if button.id == target && button.text != value {
                button.text = value.clone();
                changed = true;
            }
        }
        let hidden = self.hidden_texts.iter_mut().map(|(_, item)| item);
        for item in texts.values_mut().flatten().chain(hidden) {
            if item.id == target && item.text != value {
                item.text = value.clone();
                changed = true;
            }
        }
        changed
    }

    /// Returns whether anything changed.
    pub fn set_visible(
        &mut self,
        buttons: &mut Screens<PlayerUiButton>,
        texts: &mut Screens<PlayerUiTextBox>,
        images: &mut Screens<PlayerUiImage>,
        target: u32,
        visible: bool,
    ) -> bool {
        let mut changed = false;
        for button in buttons.values_mut().flatten() {
            if button.id == target && button.visible != visible {
                button.visible = visible;
                changed = true;
            }
        }
        changed |= park(
            texts,
            &mut self.hidden_texts,
            |item| item.id == target,
            visible,
        );
        changed |= park(
            images,
            &mut self.hidden_images,
            |item| item.id == target,
            visible,
        );
        changed
    }
}

/// Moves the matching elements between their screen and `hidden`.
fn park<T>(
    screens: &mut Screens<T>,
    hidden: &mut Vec<(String, T)>,
    matches: impl Fn(&T) -> bool,
    visible: bool,
) -> bool {
    let mut changed = false;
    if visible {
        let mut index = 0;
        while index < hidden.len() {
            if matches(&hidden[index].1) {
                let (screen, item) = hidden.remove(index);
                screens.entry(screen).or_default().push(item);
                changed = true;
            } else {
                index += 1;
            }
        }
    } else {
        for (screen, list) in screens {
            while let Some(index) = list.iter().position(&matches) {
                hidden.push((screen.clone(), list.remove(index)));
                changed = true;
            }
        }
    }
    changed
}

/// Marks a button `texture_path` as the picture of an item: the slot keeps its
/// background and the picture is drawn inside it.
pub const ITEM_ICON_PREFIX: &str = "item-icon:";

/// What one inventory slot shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotView {
    pub label: String,
    /// Image file of the item.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InventoryView {
    pub slots: Vec<SlotView>,
    /// Belt slot in use (0 = none); `None` leaves the belt borders alone.
    pub selected: Option<usize>,
}

fn slot_number(key: &str, prefix: &str) -> Option<usize> {
    key.strip_prefix(prefix)?.parse().ok()
}

type Border = ([f32; 4], f32);

impl ScriptHud {
    /// Writes slot `n` into every `slot_n` and `belt_n` button and highlights
    /// the belt slot in use. Returns whether anything changed.
    pub fn show_inventory(
        &self,
        buttons: &mut Screens<PlayerUiButton>,
        view: &InventoryView,
    ) -> bool {
        let mut changed = false;
        for (screen, list) in buttons.iter_mut() {
            let authored = self.backup.as_ref().and_then(|b| b.buttons.get(screen));
            let original =
                |role: &str| authored.and_then(|list| list.iter().find(|b| b.role == role));
            // The belt as designed in the HUD editor gives both looks: its
            // first slot is the one in use, its second one any other.
            let border = |role: &str| original(role).map(|b| (b.border_color, b.border_weight));
            let authored_normal: Option<Border> = border("belt_2");
            // Without an authored belt the template look still clears the slot
            // that was selected before.
            let normal: Border = authored_normal.unwrap_or((SLOT_BORDER, SLOT_BORDER_WEIGHT));
            let highlight: Border = border("belt_1")
                .filter(|first| *first != normal)
                .unwrap_or((SLOT_BORDER_SELECTED, 3.0));
            for button in list.iter_mut() {
                let belt = slot_number(&button.role, "belt_");
                let Some(number) = belt.or_else(|| slot_number(&button.role, "slot_")) else {
                    continue;
                };
                if let Some(slot) = number.checked_sub(1).and_then(|i| view.slots.get(i)) {
                    let text = TextValue::literal(slot.label.as_str());
                    let texture = match &slot.icon {
                        Some(path) => Some(format!("{ITEM_ICON_PREFIX}{path}")),
                        None => original(&button.role).and_then(|b| b.texture_path.clone()),
                    };
                    changed |= button.text != text || button.texture_path != texture;
                    button.text = text;
                    button.texture_path = texture;
                }
                if let (Some(number), Some(selected)) = (belt, view.selected) {
                    let (color, weight) = if number == selected {
                        highlight
                    } else {
                        normal
                    };
                    changed |= button.border_color != color || button.border_weight != weight;
                    button.border_color = color;
                    button.border_weight = weight;
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_ui::{belt_hud_elements, inventory_hud_elements};

    #[test]
    fn scripts_change_the_hud_and_stop_restores_it() {
        let (belt, numbers) = belt_hud_elements(1);
        let (inventory, _) = inventory_hud_elements(100);
        let mut buttons = Screens::from([("p".to_string(), belt), ("m".to_string(), inventory)]);
        let mut texts = Screens::from([("p".to_string(), numbers)]);
        let mut images = Screens::new();
        let labels_of = |screens: &Screens<PlayerUiButton>| {
            let mut all: Vec<(u32, String, bool)> = screens
                .values()
                .flatten()
                .map(|b| (b.id, b.text.source_text().to_string(), b.visible))
                .collect();
            all.sort();
            all
        };
        let original = (labels_of(&buttons), texts["p"].len());

        let mut hud = ScriptHud::default();
        hud.begin_play(&buttons, &texts, &images);
        let view = InventoryView {
            slots: vec![SlotView {
                label: "Key".to_string(),
                icon: None,
            }],
            selected: None,
        };
        assert!(hud.show_inventory(&mut buttons, &view));
        let shown = buttons
            .values()
            .flatten()
            .filter(|b| b.text.source_text() == "Key")
            .count();
        assert_eq!(shown, 2, "slot_1 and belt_1");

        let id = texts["p"][0].id;
        let target = id;
        assert!(hud.set_visible(&mut buttons, &mut texts, &mut images, target, false));
        assert!(!texts["p"].iter().any(|t| t.id == id));
        assert!(hud.set_text(&mut buttons, &mut texts, target, "new"));
        assert!(!hud.set_text(&mut buttons, &mut texts, target, "new"));
        assert!(hud.set_visible(&mut buttons, &mut texts, &mut images, target, true));
        assert!(texts["p"].iter().any(|t| t.text.source_text() == "new"));

        hud.end_play(&mut buttons, &mut texts, &mut images);
        assert_eq!((labels_of(&buttons), texts["p"].len()), original);
    }

    #[test]
    fn the_selected_belt_slot_takes_the_look_of_the_first_one() {
        let (belt, _) = belt_hud_elements(1);
        let mut buttons = Screens::from([("p".to_string(), belt)]);
        let looks = |screens: &Screens<PlayerUiButton>| -> Vec<Border> {
            screens["p"]
                .iter()
                .map(|b| (b.border_color, b.border_weight))
                .collect()
        };
        let authored = looks(&buttons);
        let mut hud = ScriptHud::default();
        hud.begin_play(&buttons, &Screens::new(), &Screens::new());
        let mut view = InventoryView {
            slots: vec![SlotView {
                label: String::new(),
                icon: Some("a.png".to_string()),
            }],
            selected: Some(3),
        };
        assert!(hud.show_inventory(&mut buttons, &view));
        assert_eq!(looks(&buttons)[2], authored[0]);
        assert_eq!(looks(&buttons)[0], authored[1]);
        assert_eq!(
            buttons["p"][0].texture_path.as_deref(),
            Some("item-icon:a.png")
        );
        view.selected = Some(0);
        view.slots[0].icon = None;
        assert!(hud.show_inventory(&mut buttons, &view));
        assert!(looks(&buttons).iter().all(|look| *look == authored[1]));
        assert_eq!(buttons["p"][0].texture_path, None);
    }

    #[test]
    fn selecting_another_slot_clears_the_previous_one_without_a_backup() {
        let (belt, _) = belt_hud_elements(1);
        let mut buttons = Screens::from([("p".to_string(), belt)]);
        let looks = |screens: &Screens<PlayerUiButton>| -> Vec<Border> {
            screens["p"]
                .iter()
                .map(|b| (b.border_color, b.border_weight))
                .collect()
        };
        let authored = looks(&buttons);
        let mut hud = ScriptHud::default();
        let view = |selected| InventoryView {
            slots: Vec::new(),
            selected: Some(selected),
        };
        assert!(hud.show_inventory(&mut buttons, &view(2)));
        assert_eq!(looks(&buttons)[1], authored[0]);
        assert_eq!(looks(&buttons)[0], authored[1]);
        assert!(hud.show_inventory(&mut buttons, &view(4)));
        assert_eq!(looks(&buttons)[3], authored[0]);
        assert_eq!(
            looks(&buttons)[1],
            authored[1],
            "the previous slot is cleared"
        );
        assert_eq!(looks(&buttons)[0], authored[1]);
        assert!(hud.show_inventory(&mut buttons, &view(0)));
        assert!(looks(&buttons).iter().all(|look| *look == authored[1]));
    }
}
