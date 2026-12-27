//! Globalize / make local / duplicate for the elements of the User Interface
//! accordion. The rules live in `rai_engine_core::player_ui::scope`.

use rai_engine_core::editor_defaults::player_ui::{
    DEFAULT_INVENTORY_MENU_SCREEN_NAME, is_inventory_menu_screen, is_inventory_screen_name,
};
use rai_engine_core::ipc::PlayerUiScreenInfo;
use rai_engine_core::player_ui::scope;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::hud_editor::HudElementKind;
use crate::editor::i18n::tr;
use crate::editor::ui_screens::{UiScreenEntry, UiScreenLists};

/// What a row of the accordion stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UiTarget {
    /// HUD or menu screen, by id.
    Screen(String),
    /// The belt of the shown HUD.
    Belt,
    LifeBar(u32),
}

/// Scope change waiting for its confirmation.
#[derive(Debug, Clone)]
pub(crate) struct UiScopeDraft {
    pub(crate) target: UiTarget,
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

    /// Screens of the current scene, with `active` meaning "shown here".
    pub(crate) fn shown_ui_screens(&self) -> UiScreenLists {
        self.ui_screens.shown_in(self.ui_scene())
    }

    /// Is the element shared by the whole project?
    pub(crate) fn ui_element_is_global(&self, id: u32) -> bool {
        match self.ui_element_scopes.iter().find(|scope| scope.id == id) {
            Some(scope) => scope.scene_id.is_none(),
            None => self
                .shown_ui_screens()
                .player
                .iter()
                .find(|screen| screen.active)
                .is_none_or(|screen| screen.scene_id.is_none()),
        }
    }

    pub(crate) fn set_active_hud(&mut self, id: Option<&str>) {
        let scene = self.ui_scene().unwrap_or(0);
        let mut infos = infos(&self.ui_screens.player);
        scope::activate_screen(&mut infos, scene, id);
        apply_infos(&mut self.ui_screens.player, &infos);
    }

    /// Drops the screens of scenes that no longer exist.
    pub(crate) fn prune_ui_screens(&mut self) {
        if self.scenes.scenes.is_empty() {
            return;
        }
        let scenes: Vec<u64> = self.scenes.scenes.iter().map(|scene| scene.id).collect();
        let alive = |screen: &UiScreenEntry| {
            screen
                .scene_id
                .is_none_or(|owner| scenes.contains(&u64::from(owner)))
        };
        let before = self.ui_screens.player.len() + self.ui_screens.menu.len();
        self.ui_screens.player.retain(alive);
        self.ui_screens.menu.retain(alive);
        if before != self.ui_screens.player.len() + self.ui_screens.menu.len() {
            self.sync_player_ui_screens();
            self.sync_ui_menus();
        }
    }
}

pub(crate) fn infos(screens: &[UiScreenEntry]) -> Vec<PlayerUiScreenInfo> {
    screens.iter().map(UiScreenEntry::info).collect()
}

fn apply_infos(screens: &mut [UiScreenEntry], infos: &[PlayerUiScreenInfo]) {
    for (screen, info) in screens.iter_mut().zip(infos) {
        screen.active = info.active;
        screen.scene_id = info.scene_id;
    }
}

/// Shares a row with the whole project or keeps it in the current scene.
pub(crate) fn set_scope(app: &mut EditorApp, draft: &UiScopeDraft) {
    let UiScopeDraft {
        target,
        name,
        global,
    } = draft;
    match target {
        UiTarget::Screen(id) => {
            let scene_id = if *global { None } else { app.ui_scene() };
            if !*global && scene_id.is_none() {
                return;
            }
            for menu in [false, true] {
                let list = if menu {
                    &mut app.ui_screens.menu
                } else {
                    &mut app.ui_screens.player
                };
                if !list.iter().any(|screen| &screen.id == id) {
                    continue;
                }
                let mut infos = infos(list);
                scope::set_screen_scope(&mut infos, id, scene_id);
                apply_infos(list, &infos);
                if menu {
                    app.sync_ui_menus();
                } else {
                    app.sync_player_ui_screens();
                }
            }
        }
        UiTarget::Belt => app.send_engine(json!({
            "cmd": "set_player_ui_element_scope", "target": "belt", "global": global,
        })),
        UiTarget::LifeBar(id) => app.send_engine(json!({
            "cmd": "set_player_ui_element_scope", "target": "life_bar", "id": id, "global": global,
        })),
    }
    let action = if *global {
        "globalizado"
    } else {
        "hecho local"
    };
    app.push_log(format!("[Interfaz de usuario] «{name}» {action}"), false);
}

/// `name (copy)`, numbered until no screen or key uses it.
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

/// Independent copy of a screen, local to the current scene and without open
/// key. The engine copies its content; undo removes both.
pub(crate) fn duplicate_screen(app: &mut EditorApp, id: &str) -> Option<String> {
    let (kind, source) = [
        ("player", &app.ui_screens.player),
        ("menu", &app.ui_screens.menu),
    ]
    .into_iter()
    .find_map(|(kind, list)| {
        list.iter()
            .find(|screen| screen.id == id)
            .map(|screen| (kind, screen.clone()))
    })?;
    let new_id = app.ui_screens.next_id();
    let taken = |name: &str| {
        app.ui_screens
            .player
            .iter()
            .chain(&app.ui_screens.menu)
            .any(|screen| screen.name.eq_ignore_ascii_case(name))
    };
    let mut name = copy_name(app.cli.locale, &source.name, taken);
    // An inventory copy must stay an inventory.
    if is_inventory_menu_screen(&source.id, &source.name) && !is_inventory_screen_name(&name) {
        name = format!("{DEFAULT_INVENTORY_MENU_SCREEN_NAME} {name}");
    }
    let copy = UiScreenEntry {
        id: new_id.clone(),
        name: name.clone(),
        active: false,
        open_key: String::new(),
        scene_id: app.ui_scene(),
        ..source
    };
    app.send_engine(json!({
        "cmd": "duplicate_player_ui_screen",
        "kind": kind,
        "source": id,
        "screen": copy.info(),
    }));
    if kind == "menu" {
        app.ui_screens.menu.push(copy);
    } else {
        app.ui_screens.player.push(copy);
    }
    app.push_log(
        format!("[Interfaz de usuario] Pantalla duplicada: «{name}»"),
        false,
    );
    Some(new_id)
}

/// Independent copy of a life bar of the shown HUD, local to the current scene.
pub(crate) fn duplicate_life_bar(app: &mut EditorApp, id: u32) {
    let Some(elements) = crate::editor::hud_editor::active_player_hud_elements(app).cloned() else {
        return;
    };
    let Some(source) = elements
        .items
        .iter()
        .find(|e| e.kind == HudElementKind::LifeBar && e.id == id)
    else {
        return;
    };
    let key = copy_name(app.cli.locale, &source.key, |key| {
        elements.items.iter().any(|e| e.key == key)
    });
    // The list is only emitted while its screen is being edited.
    if !app.hud_editor.open || app.hud_editor.screen_id != elements.screen_id {
        crate::editor::hud_editor::begin_edit(app, "player", &elements.screen_id);
    }
    app.send_engine(json!({ "cmd": "duplicate_player_ui_life_bar", "id": id, "key": key }));
}

/// Undo or redo of a screen duplication changed the catalog in the engine.
pub(crate) fn apply_screen_copy_changed(app: &mut EditorApp, event: &serde_json::Value) {
    let Some(id) = event.get("screen_id").and_then(serde_json::Value::as_str) else {
        return;
    };
    let kind = event.get("kind").and_then(serde_json::Value::as_str);
    let list = if kind == Some("menu") {
        &mut app.ui_screens.menu
    } else {
        &mut app.ui_screens.player
    };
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
