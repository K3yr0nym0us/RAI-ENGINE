//! Scene scope and activation of User Interface elements.
//!
//! HUDs, menus, belts and life bars are catalog entries with their own content,
//! kept under `"<kind>:<id>"`. An entry belongs to one scene (`scene_id =
//! Some`) or to the whole project (`None`). Each scene picks at most one active
//! HUD, inventory, belt and life bar; other menus are opened by their own key.
//!
//! The engine keeps in its live maps only what the current scene can show; the
//! rest waits in [`UiScopes`] so scene changes never lose anything.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::editor_defaults::player_ui::is_inventory_menu_screen;
use crate::ipc::PlayerUiScreenInfo;

use super::config::{
    PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiRadioGroup,
    PlayerUiRange, PlayerUiSelect, PlayerUiTextBox, PlayerUiTextInput,
};

/// Catalog kinds, also the prefix of the element keys.
pub const UI_KINDS: [&str; 4] = ["player", "menu", "belt", "life"];

/// Catalog entries a new project starts with.
pub const DEFAULT_BELT_ID: &str = "belt-01";
pub const DEFAULT_LIFE_ID: &str = "life-01";

/// Element types with a single active entry per scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSlot {
    Hud,
    /// A menu screen that is an inventory.
    Inventory,
    Belt,
    Life,
}

impl UiSlot {
    pub const ALL: [Self; 4] = [Self::Hud, Self::Inventory, Self::Belt, Self::Life];

    /// Slot of a catalog entry; `None` for menus that several can be used.
    pub fn of(kind: &str, id: &str, name: &str) -> Option<Self> {
        match kind {
            "player" => Some(Self::Hud),
            "menu" if is_inventory_menu_screen(id, name) => Some(Self::Inventory),
            "belt" => Some(Self::Belt),
            "life" => Some(Self::Life),
            _ => None,
        }
    }

    /// Name used by scripts and MCP.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "hud" | "player" => Some(Self::Hud),
            "inventory" => Some(Self::Inventory),
            "belt" => Some(Self::Belt),
            "life" | "life_bar" => Some(Self::Life),
            _ => None,
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::Hud => "player",
            Self::Inventory => "menu",
            Self::Belt => "belt",
            Self::Life => "life",
        }
    }
}

/// The active entry of each slot, by id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSelection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hud: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life: Option<String>,
}

impl UiSelection {
    pub fn get(&self, slot: UiSlot) -> Option<&str> {
        match slot {
            UiSlot::Hud => self.hud.as_deref(),
            UiSlot::Inventory => self.inventory.as_deref(),
            UiSlot::Belt => self.belt.as_deref(),
            UiSlot::Life => self.life.as_deref(),
        }
    }

    pub fn set(&mut self, slot: UiSlot, id: Option<String>) {
        match slot {
            UiSlot::Hud => self.hud = id,
            UiSlot::Inventory => self.inventory = id,
            UiSlot::Belt => self.belt = id,
            UiSlot::Life => self.life = id,
        }
    }
}

/// What one scene has active.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSceneSelection {
    pub scene_id: u32,
    #[serde(flatten)]
    pub active: UiSelection,
}

/// Selection of `scene`; nothing is active until something is chosen.
pub fn selection_of(all: &[UiSceneSelection], scene: u32) -> UiSelection {
    all.iter()
        .find(|s| s.scene_id == scene)
        .map(|s| s.active.clone())
        .unwrap_or_default()
}

/// Activates one entry in `scene` (replacing the previous one) or none.
pub fn activate(all: &mut Vec<UiSceneSelection>, scene: u32, slot: UiSlot, id: Option<&str>) {
    let index = all
        .iter()
        .position(|s| s.scene_id == scene)
        .unwrap_or_else(|| {
            all.push(UiSceneSelection {
                scene_id: scene,
                active: UiSelection::default(),
            });
            all.len() - 1
        });
    all[index].active.set(slot, id.map(str::to_string));
}

/// Removes an entry from every scene but `keep`.
pub fn deactivate_elsewhere(all: &mut [UiSceneSelection], id: &str, keep: Option<u32>) {
    for scene in all.iter_mut().filter(|s| Some(s.scene_id) != keep) {
        for slot in UiSlot::ALL {
            if scene.active.get(slot) == Some(id) {
                scene.active.set(slot, None);
            }
        }
    }
}

/// Is something with this scope available in `scene`?
pub fn in_scene(scope: Option<u32>, scene: u32) -> bool {
    scope.is_none_or(|owner| owner == scene)
}

/// Entries available in `scene`. A scene entry shadows a project one with the
/// same name, and takes over its open key.
pub fn visible_screens(all: &[PlayerUiScreenInfo], scene: u32) -> Vec<PlayerUiScreenInfo> {
    let local = || all.iter().filter(|s| s.scene_id == Some(scene));
    all.iter()
        .filter(|s| in_scene(s.scene_id, scene))
        .filter(|s| s.scene_id.is_some() || !local().any(|l| l.name.eq_ignore_ascii_case(&s.name)))
        .map(|screen| {
            let mut screen = screen.clone();
            if screen.scene_id.is_none()
                && !screen.open_key.is_empty()
                && local().any(|l| l.open_key.eq_ignore_ascii_case(&screen.open_key))
            {
                screen.open_key.clear();
            }
            screen
        })
        .collect()
}

/// What the copy rules need from any element kind.
pub trait ScopedElement: Clone {
    fn element_id(&self) -> u32;
    fn set_element_id(&mut self, id: u32);
}

macro_rules! scoped_element {
    ($($ty:ty),* $(,)?) => {$(
        impl ScopedElement for $ty {
            fn element_id(&self) -> u32 {
                self.id
            }
            fn set_element_id(&mut self, id: u32) {
                self.id = id;
            }
        }
    )*};
}

scoped_element!(
    PlayerUiTextBox,
    PlayerUiButton,
    PlayerUiImage,
    PlayerUiObject,
    PlayerUiTextInput,
    PlayerUiRange,
    PlayerUiSelect,
    PlayerUiRadioGroup,
    PlayerUiLifeBar,
);

/// Elements of every type, keyed by `"<kind>:<id>"`.
#[derive(Debug, Clone, Default)]
pub struct UiElements {
    pub text_boxes: HashMap<String, Vec<PlayerUiTextBox>>,
    pub buttons: HashMap<String, Vec<PlayerUiButton>>,
    pub images: HashMap<String, Vec<PlayerUiImage>>,
    pub objects: HashMap<String, Vec<PlayerUiObject>>,
    pub text_inputs: HashMap<String, Vec<PlayerUiTextInput>>,
    pub ranges: HashMap<String, Vec<PlayerUiRange>>,
    pub selects: HashMap<String, Vec<PlayerUiSelect>>,
    pub radios: HashMap<String, Vec<PlayerUiRadioGroup>>,
    pub life_bars: HashMap<String, Vec<PlayerUiLifeBar>>,
}

/// Runs `$body` once per element type, binding `$map` in each of `$set`.
macro_rules! each_type {
    ($($map:ident in $set:ident),+; $body:block) => {
        each_type!(@run [$($map in $set),+] $body,
            text_boxes, buttons, images, objects, text_inputs, ranges, selects, radios, life_bars);
    };
    (@run $bind:tt $body:block, $($field:ident),+) => {
        $( each_type!(@one $bind $body, $field); )+
    };
    (@one [$($map:ident in $set:ident),+] $body:block, $field:ident) => {{
        $( let $map = &mut $set.$field; )+
        $body
    }};
}

impl UiElements {
    pub fn ids(&self) -> HashSet<u32> {
        let mut ids = HashSet::new();
        let mut this = self.clone();
        each_type!(map in this; {
            ids.extend(map.values().flatten().map(ScopedElement::element_id));
        });
        ids
    }

    /// Takes out the whole content of the matching keys.
    pub fn take_keys(&mut self, pick: impl Fn(&str) -> bool) -> UiElements {
        let mut taken = UiElements::default();
        each_type!(map in self, out in taken; {
            let keys: Vec<String> = map.keys().filter(|key| pick(key)).cloned().collect();
            for key in keys {
                if let Some(list) = map.remove(&key) {
                    out.insert(key, list);
                }
            }
        });
        taken
    }

    /// Adds every element of `other`.
    pub fn extend(&mut self, other: &UiElements) {
        let mut other = other.clone();
        each_type!(map in self, rest in other; {
            for (key, list) in rest.drain() {
                map.entry(key).or_default().extend(list);
            }
        });
    }

    /// Moves the content of `source` to `target` under new ids, keeping the
    /// relative order so a belt label stays next to its slot.
    fn renumbered(mut self, source: &str, target: &str, next_id: &mut u32) -> Self {
        let mut old: Vec<u32> = self.ids().into_iter().collect();
        old.sort_unstable();
        let fresh: HashMap<u32, u32> = old
            .into_iter()
            .map(|id| {
                let new = *next_id;
                *next_id = next_id.saturating_add(1);
                (id, new)
            })
            .collect();
        each_type!(map in self; {
            if let Some(mut list) = map.remove(source) {
                for item in &mut list {
                    let id = fresh[&item.element_id()];
                    item.set_element_id(id);
                }
                map.insert(target.to_string(), list);
            }
        });
        self
    }
}

/// Independent copy, with fresh ids, of the content of one entry.
pub fn copy_content(all: &UiElements, source: &str, target: &str, next_id: &mut u32) -> UiElements {
    all.clone()
        .take_keys(|key| key == source)
        .renumbered(source, target, next_id)
}

/// Scope bookkeeping of one engine. The live maps travel as a [`UiElements`].
#[derive(Debug, Clone, Default)]
pub struct UiScopes {
    /// Scene being shown; 0 until the engine knows it.
    pub scene: u32,
    /// Whole catalog by kind (absent = not received yet).
    pub catalog: HashMap<String, Vec<PlayerUiScreenInfo>>,
    /// Authored choice of every scene.
    pub selections: Vec<UiSceneSelection>,
    /// What is active now: the scene's choice, or what a script picked in Play.
    pub current: UiSelection,
    /// Content of the entries the current scene cannot show.
    pub parked: UiElements,
}

impl UiScopes {
    /// Forgets everything before a project is loaded.
    pub fn reset(&mut self, scene: u32, selections: &[UiSceneSelection]) {
        *self = Self {
            scene,
            selections: selections.to_vec(),
            current: selection_of(selections, scene),
            ..Self::default()
        };
    }

    /// Back to the authored choice of the scene (play start and stop).
    pub fn restore_selection(&mut self) {
        self.current = selection_of(&self.selections, self.scene);
    }

    pub fn set_scene(&mut self, scene: u32) {
        self.scene = scene;
        self.restore_selection();
    }

    pub fn screens(&self, kind: &str) -> &[PlayerUiScreenInfo] {
        self.catalog.get(kind).map_or(&[], Vec::as_slice)
    }

    /// Entry of `slot` with this name, as a script names it.
    pub fn find_by_name(&self, slot: UiSlot, name: &str) -> Option<String> {
        visible_screens(self.screens(slot.kind()), self.scene)
            .into_iter()
            .find(|s| {
                UiSlot::of(slot.kind(), &s.id, &s.name) == Some(slot)
                    && s.name.eq_ignore_ascii_case(name)
            })
            .map(|s| s.id)
    }

    /// Keys of the active belt and life bar, drawn over the HUD.
    pub fn overlay_keys(&self) -> Vec<String> {
        [UiSlot::Belt, UiSlot::Life]
            .into_iter()
            .filter_map(|slot| Some(format!("{}:{}", slot.kind(), self.current.get(slot)?)))
            .collect()
    }

    /// Keys of the belts and life bars that are not the active ones: they are
    /// neither drawn nor addressed by scripts.
    pub fn inactive_keys<'a>(&self, keys: impl Iterator<Item = &'a String>) -> HashSet<String> {
        keys.filter(|key| {
            key.split_once(':').is_some_and(|(kind, id)| {
                (kind == "belt" && self.current.belt.as_deref() != Some(id))
                    || (kind == "life" && self.current.life.as_deref() != Some(id))
            })
        })
        .cloned()
        .collect()
    }

    fn screen_scope(&self, key: &str) -> Option<u32> {
        let (kind, id) = key.split_once(':')?;
        self.screens(kind).iter().find(|s| s.id == id)?.scene_id
    }

    /// Every element of the project.
    pub fn all(&self, live: &UiElements) -> UiElements {
        let mut all = live.clone();
        all.extend(&self.parked);
        all
    }

    /// Rebuilds the live maps for the current scene.
    pub fn arrange(&mut self, live: &mut UiElements) {
        live.extend(&std::mem::take(&mut self.parked));
        if self.scene == 0 {
            return;
        }
        let scene = self.scene;
        self.parked = live.take_keys(|key| !in_scene(self.screen_scope(key), scene));
    }

    /// Takes a new catalog of one kind; removed entries lose their content.
    pub fn set_catalog(
        &mut self,
        kind: &str,
        screens: &[PlayerUiScreenInfo],
        live: &mut UiElements,
    ) {
        let previous = self.catalog.insert(kind.to_string(), screens.to_vec());
        for old in previous.iter().flatten() {
            if !screens.iter().any(|s| s.id == old.id) {
                self.drop_content(&format!("{kind}:{}", old.id), live);
            }
        }
    }

    pub fn drop_content(&mut self, key: &str, live: &mut UiElements) {
        live.take_keys(|k| k == key);
        self.parked.take_keys(|k| k == key);
    }

    /// A deleted scene takes its entries, their content and its selection.
    pub fn drop_scene(&mut self, scene: u32, live: &mut UiElements) {
        let doomed: Vec<String> = self
            .catalog
            .iter()
            .flat_map(|(kind, list)| {
                list.iter()
                    .filter(|s| s.scene_id == Some(scene))
                    .map(move |s| format!("{kind}:{}", s.id))
            })
            .collect();
        for key in &doomed {
            self.drop_content(key, live);
        }
        for list in self.catalog.values_mut() {
            list.retain(|s| s.scene_id != Some(scene));
        }
        self.selections.retain(|s| s.scene_id != scene);
    }
}

/// A duplication that can be undone and redone as one step.
#[derive(Debug, Clone)]
pub struct UiCopy {
    /// Entry added to the catalog, with its kind.
    pub kind: String,
    pub screen: PlayerUiScreenInfo,
    pub elements: UiElements,
    /// The next toggle removes the copy (`true`) or brings it back.
    pub present: bool,
}

#[cfg(test)]
mod tests;
