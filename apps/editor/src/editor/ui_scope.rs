//! Activate, globalize, make local and duplicate the elements of the User
//! Interface accordion. The rules live in `rai_engine_core::player_ui::scope`.

use rai_engine_core::editor_defaults::player_ui::{
    DEFAULT_INVENTORY_MENU_SCREEN_NAME, is_inventory_menu_screen, is_inventory_screen_name,
};
use rai_engine_core::ipc::PlayerUiScreenInfo;
use rai_engine_core::player_ui::scope::{self, UI_KINDS, UiSlot};
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::ui_screens::{UiScreenEntry, UiScreenLists};

/// Scope change waiting for its confirmation.
#[derive(Debug, Clone)]
pub(crate) struct UiScopeDraft {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) global: bool,
}

impl EditorApp {
    /// Scene that owns what is created now; `None` before the scene list arrives.
    pub(crate) fn ui_scene(&self) -> Option<u32> {
        u32::try_from(self.scenes.active_scene_id)
            .ok()
            .filter(|id| *id != 0)
    }

    /// Entries the current scene can use.
    pub(crate) fn shown_ui_screens(&self) -> UiScreenLists {
        self.ui_screens.shown_in(self.ui_scene())
    }

    /// Active entry of a slot in the current scene.
    pub(crate) fn ui_active(&self, slot: UiSlot) -> Option<String> {
        let scene = self.ui_scene().unwrap_or(1);
        scope::selection_of(&self.ui_screens.selections, scene)
            .get(slot)
            .map(str::to_string)
    }

    /// Activates one entry of a slot, deactivating the previous one, or none.
    pub(crate) fn activate_ui(&mut self, slot: UiSlot, id: Option<&str>) {
        let scene = self.ui_scene().unwrap_or(1);
        scope::activate(&mut self.ui_screens.selections, scene, slot, id);
        self.sync_ui_selection();
    }

    /// Activates a just created entry when its slot has none.
    pub(crate) fn activate_ui_if_free(&mut self, id: &str) {
        let Some(slot) = self
            .ui_screens
            .find(id)
            .and_then(|(kind, entry)| UiSlot::of(kind, id, &entry.name))
        else {
            return;
        };
        if self.ui_active(slot).is_none() {
            self.activate_ui(slot, Some(id));
        }
    }

    /// Catalogs the engine does not read from the scene, and the active choices.
    pub(crate) fn sync_ui_catalogs(&self) {
        self.sync_ui_menus();
        self.sync_ui_overlays("belt");
        self.sync_ui_overlays("life");
        self.sync_ui_selection();
    }

    /// Follows the scene list: entries of deleted scenes go with them, and a
    /// new scene starts with the project-wide choices of the first scene.
    pub(crate) fn prune_ui_screens(&mut self) {
        if self.scenes.scenes.is_empty() {
            return;
        }
        let scenes: Vec<u32> = self
            .scenes
            .scenes
            .iter()
            .filter_map(|scene| u32::try_from(scene.id).ok())
            .collect();
        for kind in UI_KINDS {
            let list = self.ui_screens.list_mut(kind);
            let before = list.len();
            list.retain(|screen| screen.scene_id.is_none_or(|owner| scenes.contains(&owner)));
            if before != list.len() {
                self.sync_ui_kind(kind);
            }
        }
        if seed_scene_selections(&mut self.ui_screens, &scenes) {
            self.sync_ui_selection();
        }
    }
}

/// Keeps one selection per existing scene; `true` when something changed.
fn seed_scene_selections(screens: &mut UiScreenLists, scenes: &[u32]) -> bool {
    let before = screens.selections.clone();
    screens
        .selections
        .retain(|selection| scenes.contains(&selection.scene_id));
    let Some(template) = scenes
        .iter()
        .find_map(|id| screens.selections.iter().find(|s| s.scene_id == *id))
        .cloned()
    else {
        return before != screens.selections;
    };
    for &scene in scenes {
        if screens.selections.iter().any(|s| s.scene_id == scene) {
            continue;
        }
        let mut selection = template.clone();
        selection.scene_id = scene;
        for slot in UiSlot::ALL {
            let shared = selection.active.get(slot).is_some_and(|id| {
                screens
                    .find(id)
                    .is_some_and(|(_, entry)| entry.scene_id.is_none())
            });
            if !shared {
                selection.active.set(slot, None);
            }
        }
        screens.selections.push(selection);
    }
    before != screens.selections
}

pub(crate) fn infos(screens: &[UiScreenEntry]) -> Vec<PlayerUiScreenInfo> {
    screens.iter().map(UiScreenEntry::info).collect()
}

/// Shares an entry with the whole project or keeps it in the current scene.
pub(crate) fn set_scope(app: &mut EditorApp, draft: &UiScopeDraft) {
    let UiScopeDraft { id, name, global } = draft;
    let scene_id = if *global { None } else { app.ui_scene() };
    if !*global && scene_id.is_none() {
        return;
    }
    let Some((kind, _)) = app.ui_screens.find(id) else {
        return;
    };
    for screen in app.ui_screens.list_mut(kind) {
        if screen.id == *id {
            screen.scene_id = scene_id;
        }
    }
    app.sync_ui_kind(kind);
    // Other scenes can no longer use it.
    if !*global {
        scope::deactivate_elsewhere(&mut app.ui_screens.selections, id, scene_id);
        app.sync_ui_selection();
    }
    let action = if *global {
        "globalizado"
    } else {
        "hecho local"
    };
    app.push_log(format!("[Interfaz de usuario] «{name}» {action}"), false);
}

/// `name (copy)`, numbered until no entry uses it.
fn copy_name(locale: Locale, name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = format!("{name} ({})", tr(locale, "copy"));
    let mut candidate = base.clone();
    let mut suffix = 2;
    while taken(&candidate) {
        candidate = format!("{base} {suffix}");
        suffix += 1;
    }
    candidate
}

/// Independent copy of an entry, local to the current scene, without open key
/// and not active. The engine copies its content; undo removes both.
pub(crate) fn duplicate_screen(app: &mut EditorApp, id: &str) -> Option<String> {
    let (kind, source) = app
        .ui_screens
        .find(id)
        .map(|(kind, entry)| (kind, entry.clone()))?;
    let new_id = app.ui_screens.next_id();
    let taken = |name: &str| {
        UI_KINDS.into_iter().any(|kind| {
            app.ui_screens
                .list(kind)
                .iter()
                .any(|screen| screen.name.eq_ignore_ascii_case(name))
        })
    };
    let mut name = copy_name(app.cli.locale, &source.name, taken);
    // An inventory copy must stay an inventory.
    if kind == "menu"
        && is_inventory_menu_screen(&source.id, &source.name)
        && !is_inventory_screen_name(&name)
    {
        name = format!("{DEFAULT_INVENTORY_MENU_SCREEN_NAME} {name}");
    }
    let copy = UiScreenEntry {
        id: new_id.clone(),
        name: name.clone(),
        open_key: String::new(),
        open_sound: String::new(),
        back_sound: String::new(),
        scene_id: app.ui_scene(),
        ..source
    };
    app.send_engine(json!({
        "cmd": "duplicate_player_ui_screen",
        "kind": kind,
        "source": id,
        "screen": copy.info(),
    }));
    app.ui_screens.list_mut(kind).push(copy);
    app.push_log(
        format!("[Interfaz de usuario] Elemento duplicado: «{name}»"),
        false,
    );
    Some(new_id)
}

/// Undo or redo of a duplication changed the catalog in the engine.
pub(crate) fn apply_screen_copy_changed(app: &mut EditorApp, event: &serde_json::Value) {
    let Some(id) = event.get("screen_id").and_then(serde_json::Value::as_str) else {
        return;
    };
    let kind = event.get("kind").and_then(serde_json::Value::as_str);
    let list = app.ui_screens.list_mut(kind.unwrap_or("player"));
    list.retain(|screen| screen.id != id);
    if let Some(screen) = event
        .get("screen")
        .and_then(|screen| serde_json::from_value::<PlayerUiScreenInfo>(screen.clone()).ok())
    {
        list.push(UiScreenEntry::from(screen));
    }
}

#[cfg(test)]
mod tests;
