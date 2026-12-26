//! HUD changes requested by scripts, shared by both engines: text, visibility
//! and the inventory shown in the `slot_N` / `belt_N` slots.

use std::collections::HashMap;

use super::{PlayerUiButton, PlayerUiImage, PlayerUiTextBox};
use crate::i18n::TextValue;

type Screens<T> = HashMap<String, Vec<T>>;

/// Which elements a script means: a button `key` or any element id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HudTarget {
    Key(String),
    Id(u32),
}

impl HudTarget {
    fn matches_button(&self, button: &PlayerUiButton) -> bool {
        match self {
            Self::Key(key) => button.key == *key,
            Self::Id(id) => button.id == *id,
        }
    }

    fn matches_id(&self, element: u32) -> bool {
        matches!(self, Self::Id(id) if *id == element)
    }
}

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
        target: &HudTarget,
        text: &str,
    ) -> bool {
        let value = TextValue::literal(text);
        let mut changed = false;
        for button in buttons.values_mut().flatten() {
            if target.matches_button(button) && button.text != value {
                button.text = value.clone();
                changed = true;
            }
        }
        let hidden = self.hidden_texts.iter_mut().map(|(_, item)| item);
        for item in texts.values_mut().flatten().chain(hidden) {
            if target.matches_id(item.id) && item.text != value {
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
        target: &HudTarget,
        visible: bool,
    ) -> bool {
        let mut changed = false;
        for button in buttons.values_mut().flatten() {
            if target.matches_button(button) && button.visible != visible {
                button.visible = visible;
                changed = true;
            }
        }
        if let HudTarget::Id(id) = *target {
            changed |= park(texts, &mut self.hidden_texts, |item| item.id == id, visible);
            changed |= park(
                images,
                &mut self.hidden_images,
                |item| item.id == id,
                visible,
            );
        }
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

/// Writes `labels[n - 1]` into every `slot_n` and `belt_n` button.
pub fn show_inventory(buttons: &mut Screens<PlayerUiButton>, labels: &[String]) -> bool {
    let mut changed = false;
    for button in buttons.values_mut().flatten() {
        let number = button
            .key
            .strip_prefix("slot_")
            .or_else(|| button.key.strip_prefix("belt_"))
            .and_then(|suffix| suffix.parse::<usize>().ok());
        let Some(label) = number
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| labels.get(index))
        else {
            continue;
        };
        let value = TextValue::literal(label.as_str());
        if button.text != value {
            button.text = value;
            changed = true;
        }
    }
    changed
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
        assert!(show_inventory(&mut buttons, &["Key".to_string()]));
        let shown = buttons
            .values()
            .flatten()
            .filter(|b| b.text.source_text() == "Key")
            .count();
        assert_eq!(shown, 2, "slot_1 and belt_1");

        let id = texts["p"][0].id;
        let target = HudTarget::Id(id);
        assert!(hud.set_visible(&mut buttons, &mut texts, &mut images, &target, false));
        assert!(!texts["p"].iter().any(|t| t.id == id));
        assert!(hud.set_text(&mut buttons, &mut texts, &target, "new"));
        assert!(!hud.set_text(&mut buttons, &mut texts, &target, "new"));
        assert!(hud.set_visible(&mut buttons, &mut texts, &mut images, &target, true));
        assert!(texts["p"].iter().any(|t| t.text.source_text() == "new"));

        hud.end_play(&mut buttons, &mut texts, &mut images);
        assert_eq!((labels_of(&buttons), texts["p"].len()), original);
    }
}
