//! Scene scope of User Interface elements.
//!
//! A screen belongs to one scene (`scene_id = Some`) or to the whole project
//! (`None`). Elements inherit their screen's scope unless an override says
//! otherwise: local to one scene on a project screen, or pinned project-wide,
//! in which case it is drawn on whatever HUD the current scene shows.
//!
//! The engine keeps in its live maps only what the current scene shows; the
//! rest waits in [`UiScopes`] so scene changes never lose anything.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::ipc::PlayerUiScreenInfo;

use super::config::{
    PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiRadioGroup,
    PlayerUiRange, PlayerUiSelect, PlayerUiTextBox, PlayerUiTextInput,
};
use super::defaults::is_belt_slot_key;

/// Persisted override of one element: `scene_id = None` pins it project-wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiElementScope {
    pub id: u32,
    #[serde(default)]
    pub scene_id: Option<u32>,
}

/// Is something with this scope shown in `scene`?
pub fn in_scene(scope: Option<u32>, scene: u32) -> bool {
    scope.is_none_or(|owner| owner == scene)
}

/// Screens shown in `scene`. A screen of the scene shadows a project screen
/// with the same name, and takes over its open key.
pub fn visible_screens(all: &[PlayerUiScreenInfo], scene: u32) -> Vec<PlayerUiScreenInfo> {
    let local = || all.iter().filter(|s| s.scene_id == Some(scene));
    let active = effective_active(all, scene);
    all.iter()
        .filter(|s| in_scene(s.scene_id, scene))
        .filter(|s| s.scene_id.is_some() || !local().any(|l| l.name.eq_ignore_ascii_case(&s.name)))
        .map(|screen| {
            let mut screen = screen.clone();
            screen.active = active.as_deref() == Some(screen.id.as_str());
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

/// HUD shown in `scene`: its own active screen, else the project's.
pub fn effective_active(all: &[PlayerUiScreenInfo], scene: u32) -> Option<String> {
    all.iter()
        .find(|s| s.active && s.scene_id == Some(scene))
        .or_else(|| all.iter().find(|s| s.active && s.scene_id.is_none()))
        .map(|s| s.id.clone())
}

/// Turns a HUD on (or the shown one off) as seen from `scene`, leaving the
/// choice of other scenes untouched.
pub fn activate_screen(all: &mut [PlayerUiScreenInfo], scene: u32, id: Option<&str>) {
    let Some(id) = id else {
        if let Some(shown) = effective_active(all, scene)
            && let Some(screen) = all.iter_mut().find(|s| s.id == shown)
        {
            screen.active = false;
        }
        return;
    };
    let Some(global) = all
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.scene_id.is_none())
    else {
        return;
    };
    for screen in all.iter_mut() {
        if screen.id == id {
            screen.active = true;
        } else if screen.scene_id == Some(scene) || (global && screen.scene_id.is_none()) {
            screen.active = false;
        }
    }
}

/// Moves a screen between one scene and the whole project.
pub fn set_screen_scope(all: &mut [PlayerUiScreenInfo], id: &str, scene_id: Option<u32>) {
    let Some(active) = all.iter().find(|s| s.id == id).map(|s| s.active) else {
        return;
    };
    for screen in all.iter_mut() {
        if screen.id == id {
            screen.scene_id = scene_id;
        } else if active && scene_id.is_none() && screen.scene_id.is_none() {
            // The screen just shared is the project HUD from now on.
            screen.active = false;
        }
    }
}

/// What the shadowing and copy rules need from any element kind.
pub trait ScopedElement: Clone {
    fn element_id(&self) -> u32;
    fn element_key(&self) -> &str;
    fn set_element_id(&mut self, id: u32);
}

macro_rules! scoped_element {
    ($($ty:ty),* $(,)?) => {$(
        impl ScopedElement for $ty {
            fn element_id(&self) -> u32 {
                self.id
            }
            fn element_key(&self) -> &str {
                &self.key
            }
            fn set_element_id(&mut self, id: u32) {
                self.id = id;
            }
        }
    )*};
    (keyless $($ty:ty),* $(,)?) => {$(
        impl ScopedElement for $ty {
            fn element_id(&self) -> u32 {
                self.id
            }
            fn element_key(&self) -> &str {
                ""
            }
            fn set_element_id(&mut self, id: u32) {
                self.id = id;
            }
        }
    )*};
}

scoped_element!(
    PlayerUiButton,
    PlayerUiLifeBar,
    PlayerUiRange,
    PlayerUiSelect,
    PlayerUiRadioGroup,
    PlayerUiTextInput,
);
scoped_element!(keyless PlayerUiTextBox, PlayerUiImage, PlayerUiObject);

/// Elements of every kind, keyed by `"<kind>:<screen id>"`.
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

/// Runs `$body` once per element kind, binding `$map` in each of `$set`.
macro_rules! each_kind {
    ($($map:ident in $set:ident),+; $body:block) => {
        each_kind!(@run [$($map in $set),+] $body,
            text_boxes, buttons, images, objects, text_inputs, ranges, selects, radios, life_bars);
    };
    (@run $bind:tt $body:block, $($field:ident),+) => {
        $( each_kind!(@one $bind $body, $field); )+
    };
    (@one [$($map:ident in $set:ident),+] $body:block, $field:ident) => {{
        $( let $map = &mut $set.$field; )+
        $body
    }};
}

fn take_where<T: Clone>(
    map: &mut HashMap<String, Vec<T>>,
    mut pick: impl FnMut(&str, &T) -> bool,
) -> Vec<(String, T)> {
    let mut taken = Vec::new();
    for (key, list) in map.iter_mut() {
        list.retain(|item| {
            let hit = pick(key, item);
            if hit {
                taken.push((key.clone(), item.clone()));
            }
            !hit
        });
    }
    map.retain(|_, list| !list.is_empty());
    taken
}

fn put<T>(map: &mut HashMap<String, Vec<T>>, items: Vec<(String, T)>) {
    for (key, item) in items {
        map.entry(key).or_default().push(item);
    }
}

/// Scope bookkeeping of one engine. The live maps travel as a [`UiElements`].
#[derive(Debug, Clone, Default)]
pub struct UiScopes {
    /// Scene being shown; 0 until the engine knows it.
    pub scene: u32,
    /// Whole screen catalog, one list per kind (`None` = not received yet).
    pub player: Option<Vec<PlayerUiScreenInfo>>,
    pub menu: Option<Vec<PlayerUiScreenInfo>>,
    /// Element overrides (see [`UiElementScope`]).
    pub elements: HashMap<u32, Option<u32>>,
    /// Elements the current scene does not show.
    pub parked: UiElements,
    /// Screen of every pinned element ever drawn elsewhere: id to home key.
    /// Kept across arrangements so a restored play snapshot cannot re-home it.
    home: HashMap<u32, String>,
}

impl UiScopes {
    /// Forgets everything before a project is loaded.
    pub fn reset(&mut self, scene: u32, scopes: &[UiElementScope]) {
        *self = Self {
            scene,
            elements: scopes.iter().map(|s| (s.id, s.scene_id)).collect(),
            ..Self::default()
        };
    }

    /// Scope of the screen behind a `"<kind>:<id>"` key; unknown screens are
    /// project screens.
    pub fn screen_scope(&self, key: &str) -> Option<u32> {
        let (kind, id) = key.split_once(':')?;
        let list = if kind == "menu" {
            &self.menu
        } else {
            &self.player
        };
        list.as_ref()?.iter().find(|s| s.id == id)?.scene_id
    }

    fn element_scope(&self, key: &str, id: u32) -> Option<u32> {
        match self.elements.get(&id) {
            Some(scope) => *scope,
            None => self.screen_scope(key),
        }
    }

    /// Persisted overrides of the elements that still exist.
    pub fn export(&self, all: &UiElements) -> Vec<UiElementScope> {
        let ids = all.ids();
        let mut out: Vec<UiElementScope> = self
            .elements
            .iter()
            .filter(|(id, _)| ids.contains(id))
            .map(|(id, scene_id)| UiElementScope {
                id: *id,
                scene_id: *scene_id,
            })
            .collect();
        out.sort_by_key(|scope| scope.id);
        out
    }

    /// Every element of the project, each on its own screen.
    pub fn all(&self, live: &UiElements) -> UiElements {
        let mut all = live.clone();
        let mut parked = self.parked.clone();
        each_kind!(map in all, rest in parked; {
            let away = take_where(map, |key, item| {
                self.home
                    .get(&item.element_id())
                    .is_some_and(|home| home != key)
            });
            put(
                map,
                away.into_iter()
                    .map(|(key, item)| {
                        let home = self.home.get(&item.element_id()).cloned().unwrap_or(key);
                        (home, item)
                    })
                    .collect(),
            );
            for (key, list) in rest.drain() {
                let known: HashSet<u32> = map
                    .values()
                    .flatten()
                    .map(ScopedElement::element_id)
                    .collect();
                map.entry(key)
                    .or_default()
                    .extend(list.into_iter().filter(|i| !known.contains(&i.element_id())));
            }
            map.retain(|_, list| !list.is_empty());
        });
        all
    }

    /// Rebuilds the live maps for the current scene. `hud` is the key of the
    /// screen the scene shows, where pinned elements are drawn.
    pub fn arrange(&mut self, live: &mut UiElements, hud: Option<&str>) {
        *live = self.all(live);
        self.parked = UiElements::default();
        if self.scene == 0 {
            return;
        }

        let scene = self.scene;
        // Elements of other scenes wait their turn.
        let mut parked = UiElements::default();
        each_kind!(map in live, rest in parked; {
            let hidden = take_where(map, |key, item| {
                let id = item.element_id();
                match self.elements.get(&id) {
                    Some(None) => false,
                    _ => !in_scene(self.element_scope(key, id), scene),
                }
            });
            put(rest, hidden);
        });

        if let Some(hud) = hud {
            each_kind!(map in live; {
                let away = take_where(map, |key, item| {
                    key != hud
                        && key.starts_with("player:")
                        && self.elements.get(&item.element_id()) == Some(&None)
                });
                for (key, item) in away {
                    self.home.entry(item.element_id()).or_insert(key);
                    put(map, vec![(hud.to_string(), item)]);
                }
            });
        }

        self.shadow(live, &mut parked);
        self.parked = parked;
    }

    /// An element of the scene hides a project one with the same key on the
    /// same screen; a belt of the scene hides the whole project belt.
    fn shadow(&self, live: &mut UiElements, parked: &mut UiElements) {
        let local = |key: &str, id: u32| self.element_scope(key, id).is_some();
        let mut belts: HashSet<u32> = HashSet::new();
        for (key, buttons) in &live.buttons {
            let slots = || buttons.iter().filter(|b| is_belt_slot_key(&b.key));
            if slots().any(|b| local(key, b.id)) {
                let texts = live.text_boxes.get(key).map_or(&[][..], Vec::as_slice);
                belts.extend(
                    slots()
                        .filter(|b| !local(key, b.id))
                        .flat_map(|b| belt_slot_ids(b, texts)),
                );
            }
        }
        each_kind!(map in live, rest in parked; {
            let owned: HashSet<(String, String)> = map
                .iter()
                .flat_map(|(key, list)| {
                    list.iter()
                        .filter(|i| local(key, i.element_id()) && !i.element_key().is_empty())
                        .map(|i| (key.clone(), i.element_key().to_string()))
                })
                .collect();
            let hidden = take_where(map, |key, item| {
                let id = item.element_id();
                belts.contains(&id)
                    || (!local(key, id)
                        && owned.contains(&(key.to_string(), item.element_key().to_string())))
            });
            for (key, item) in hidden {
                let home = self.home.get(&item.element_id()).cloned().unwrap_or(key);
                put(rest, vec![(home, item)]);
            }
        });
    }

    /// Takes a new catalog of one kind: removed screens lose their content, and
    /// a screen that moved into one scene keeps only what that scene sees.
    pub fn set_catalog(
        &mut self,
        kind: &str,
        screens: &[PlayerUiScreenInfo],
        live: &mut UiElements,
    ) {
        let previous = if kind == "menu" {
            self.menu.replace(screens.to_vec())
        } else {
            self.player.replace(screens.to_vec())
        };
        let Some(previous) = previous else {
            return;
        };
        for old in &previous {
            let key = format!("{kind}:{}", old.id);
            match screens.iter().find(|s| s.id == old.id) {
                None => self.drop_screen(&key, live),
                Some(new) if new.scene_id != old.scene_id => {
                    let Some(owner) = new.scene_id else {
                        continue;
                    };
                    let all = self.all(live);
                    let mut foreign = HashSet::new();
                    for id in all.ids_of(&key) {
                        match self.elements.get(&id) {
                            Some(Some(scene)) if *scene == owner => {
                                self.elements.remove(&id);
                            }
                            Some(Some(_)) => {
                                foreign.insert(id);
                            }
                            _ => {}
                        }
                    }
                    self.remove_ids(&foreign, live);
                }
                Some(_) => {}
            }
        }
    }

    fn drop_screen(&mut self, key: &str, live: &mut UiElements) {
        let ids: HashSet<u32> = self.all(live).ids_of(key);
        self.remove_ids(&ids, live);
    }

    /// Deletes elements wherever they are.
    pub fn remove_ids(&mut self, ids: &HashSet<u32>, live: &mut UiElements) {
        live.remove_ids(ids);
        self.parked.remove_ids(ids);
        for id in ids {
            self.elements.remove(id);
            self.home.remove(id);
        }
    }

    /// A deleted scene takes its screens and elements with it.
    pub fn drop_scene(&mut self, scene: u32, live: &mut UiElements) {
        let mut doomed: HashSet<u32> = self
            .elements
            .iter()
            .filter(|(_, owner)| **owner == Some(scene))
            .map(|(id, _)| *id)
            .collect();
        let all = self.all(live);
        for (kind, list) in [("player", &self.player), ("menu", &self.menu)] {
            for screen in list.iter().flatten() {
                if screen.scene_id == Some(scene) {
                    doomed.extend(all.ids_of(&format!("{kind}:{}", screen.id)));
                }
            }
        }
        self.remove_ids(&doomed, live);
        for list in [&mut self.player, &mut self.menu].into_iter().flatten() {
            list.retain(|s| s.scene_id != Some(scene));
        }
    }

    /// Shares elements with the whole project or keeps them in this scene.
    pub fn set_global(&mut self, ids: &[u32], global: bool, live: &UiElements) {
        for &id in ids {
            if global {
                self.elements.insert(id, None);
                continue;
            }
            // It stays where it is being looked at.
            self.home.remove(&id);
            match live.key_of(id) {
                Some(key) if self.screen_scope(&key) == Some(self.scene) => {
                    self.elements.remove(&id);
                }
                _ => {
                    self.elements.insert(id, Some(self.scene));
                }
            }
        }
    }

    /// New rows with their own globe start in the current scene.
    pub fn keep_in_scene(&mut self, key: &str, ids: &[u32]) {
        if self.scene != 0 && self.screen_scope(key).is_none() {
            for &id in ids {
                self.elements.insert(id, Some(self.scene));
            }
        }
    }

    /// Independent copy, with fresh ids, of what this scene sees on a screen.
    pub fn copy_screen(
        &self,
        live: &UiElements,
        source: &str,
        target: &str,
        next_id: &mut u32,
    ) -> UiElements {
        let mut shown = self.all(live);
        let scene = self.scene;
        each_kind!(map in shown; {
            map.retain(|key, _| key == source);
            if let Some(list) = map.get_mut(source) {
                list.retain(|i| {
                    self.elements
                        .get(&i.element_id())
                        .is_none_or(|owner| in_scene(*owner, scene))
                });
            }
        });
        self.shadow(&mut shown, &mut UiElements::default());
        shown.renumbered(source, target, next_id)
    }
}

/// Ids of the belt slot and its number label.
fn belt_slot_ids(button: &PlayerUiButton, texts: &[PlayerUiTextBox]) -> Vec<u32> {
    let mut ids = vec![button.id];
    let number = button.key.rsplit('_').next().unwrap_or_default();
    let label = button.id.saturating_add(1);
    if texts
        .iter()
        .any(|t| t.id == label && t.text.source_text() == number)
    {
        ids.push(label);
    }
    ids
}

impl UiElements {
    pub fn ids(&self) -> HashSet<u32> {
        let mut ids = HashSet::new();
        let mut this = self.clone();
        each_kind!(map in this; {
            ids.extend(map.values().flatten().map(ScopedElement::element_id));
        });
        ids
    }

    fn ids_of(&self, key: &str) -> HashSet<u32> {
        let mut ids = HashSet::new();
        let mut this = self.clone();
        each_kind!(map in this; {
            ids.extend(
                map.get(key)
                    .into_iter()
                    .flatten()
                    .map(ScopedElement::element_id),
            );
        });
        ids
    }

    fn key_of(&self, id: u32) -> Option<String> {
        let mut found = None;
        let mut this = self.clone();
        each_kind!(map in this; {
            for (key, list) in map.iter() {
                if list.iter().any(|i| i.element_id() == id) {
                    found = Some(key.clone());
                }
            }
        });
        found
    }

    /// Belt ids of a screen: its slots and their number labels.
    pub fn belt_ids(&self, key: &str) -> Vec<u32> {
        let texts = self.text_boxes.get(key).map_or(&[][..], Vec::as_slice);
        self.buttons
            .get(key)
            .into_iter()
            .flatten()
            .filter(|b| is_belt_slot_key(&b.key))
            .flat_map(|b| belt_slot_ids(b, texts))
            .collect()
    }

    pub fn remove_ids(&mut self, ids: &HashSet<u32>) {
        each_kind!(map in self; {
            take_where(map, |_, item| ids.contains(&item.element_id()));
        });
    }

    /// Adds every element of `other`.
    pub fn extend(&mut self, other: &UiElements) {
        let mut other = other.clone();
        each_kind!(map in self, rest in other; {
            for (key, list) in rest.drain() {
                map.entry(key).or_default().extend(list);
            }
        });
    }

    /// The elements of `source` moved to `target` under new ids, keeping the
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
        each_kind!(map in self; {
            if let Some(mut list) = map.remove(source) {
                for item in &mut list {
                    let id = fresh[&item.element_id()];
                    item.set_element_id(id);
                }
                if !list.is_empty() {
                    map.insert(target.to_string(), list);
                }
            }
        });
        self
    }
}

/// A duplication that can be undone and redone as one step.
#[derive(Debug, Clone, Default)]
pub struct UiCopy {
    /// Screen added to the catalog, with its kind.
    pub screen: Option<(String, PlayerUiScreenInfo)>,
    pub elements: UiElements,
    pub scopes: Vec<UiElementScope>,
    /// The next toggle removes the copy (`true`) or brings it back.
    pub present: bool,
}

/// `key`, or `key` with the first free number when it is taken.
pub fn unique_key(wanted: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(wanted) {
        return wanted.to_string();
    }
    (2..)
        .map(|n| format!("{wanted} {n}"))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_else(|| wanted.to_string())
}

#[cfg(test)]
mod tests;
