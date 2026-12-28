//! Catálogo de pantallas de UI gestionado por el editor nativo (fuente de verdad).

use rai_engine_core::ipc::PlayerUiScreenInfo;
use rai_engine_core::player_ui::scope::{self, UI_KINDS, UiSceneSelection};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiScreenEntry {
    pub id: String,
    pub name: String,
    /// Script Rhai controlador (menús).
    pub script_rhai: String,
    /// Tecla que abre/cierra el menú en play (p. ej. "ESC").
    pub open_key: String,
    pub open_sound: String,
    pub back_sound: String,
    /// Owning scene; `None` = shown in every scene.
    pub scene_id: Option<u32>,
}

impl UiScreenEntry {
    pub fn info(&self) -> PlayerUiScreenInfo {
        PlayerUiScreenInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            script_rhai: self.script_rhai.clone(),
            open_key: self.open_key.clone(),
            open_sound: self.open_sound.clone(),
            back_sound: self.back_sound.clone(),
            scene_id: self.scene_id,
        }
    }
}

impl From<PlayerUiScreenInfo> for UiScreenEntry {
    fn from(info: PlayerUiScreenInfo) -> Self {
        Self {
            id: info.id,
            name: info.name,
            script_rhai: info.script_rhai,
            open_key: info.open_key,
            open_sound: info.open_sound,
            back_sound: info.back_sound,
            scene_id: info.scene_id,
        }
    }
}

/// Example controller of the 3D game menu. Tabs, setting rows and the resume,
/// Build menu buttons carry roles; resume, restart and quit work without a script.
pub const DEMO_SETTINGS_MENU_SCRIPT: &str = "\
// Game menu controller (User Interface > UI Menu > Settings).\n\
// Built-in menu roles need no code: tabs, settings, resume,\n\
// menu_restart and menu_quit. Add your own buttons and handle them here.\n\
\n\
fn on_ui_start() {}\n\
\n\
fn on_ui_click(id) {}\n\
\n\
fn on_ui_close() {}\n\
";
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiScreenLists {
    pub player: Vec<UiScreenEntry>,
    pub menu: Vec<UiScreenEntry>,
    pub belt: Vec<UiScreenEntry>,
    pub life: Vec<UiScreenEntry>,
    /// Active HUD, inventory, belt and life bar of every scene.
    pub selections: Vec<UiSceneSelection>,
}

impl UiScreenLists {
    /// Carga inicial desde el `ProjectState` le�do del `manifest.json`.
    pub fn from_state(state: &crate::editor::project_state::ProjectState) -> Self {
        let parse = |list: &Vec<Value>| parse_screens(Some(&Value::Array(list.clone())));
        Self {
            player: parse(&state.player_ui_screens),
            menu: parse(&state.menu_ui_screens),
            belt: parse(&state.belt_ui_screens),
            life: parse(&state.life_ui_screens),
            selections: state
                .ui_selections
                .iter()
                .filter_map(|value| serde_json::from_value(value.clone()).ok())
                .collect(),
        }
    }

    /// Entries of one kind (`player`, `menu`, `belt` or `life`).
    pub fn list(&self, kind: &str) -> &[UiScreenEntry] {
        match kind {
            "menu" => &self.menu,
            "belt" => &self.belt,
            "life" => &self.life,
            _ => &self.player,
        }
    }

    pub fn list_mut(&mut self, kind: &str) -> &mut Vec<UiScreenEntry> {
        match kind {
            "menu" => &mut self.menu,
            "belt" => &mut self.belt,
            "life" => &mut self.life,
            _ => &mut self.player,
        }
    }

    fn all(&self) -> impl Iterator<Item = &UiScreenEntry> {
        UI_KINDS.into_iter().flat_map(|kind| self.list(kind))
    }

    /// Entry with this id and its kind.
    pub fn find(&self, id: &str) -> Option<(&'static str, &UiScreenEntry)> {
        UI_KINDS.into_iter().find_map(|kind| {
            let entry = self.list(kind).iter().find(|screen| screen.id == id)?;
            Some((kind, entry))
        })
    }

    /// The entries a scene can use.
    pub fn shown_in(&self, scene: Option<u32>) -> Self {
        let Some(scene) = scene else {
            return self.clone();
        };
        let visible = |list: &[UiScreenEntry]| -> Vec<UiScreenEntry> {
            list.iter()
                .filter(|screen| scope::in_scene(screen.scene_id, scene))
                .cloned()
                .collect()
        };
        Self {
            player: visible(&self.player),
            menu: visible(&self.menu),
            belt: visible(&self.belt),
            life: visible(&self.life),
            selections: self.selections.clone(),
        }
    }

    #[cfg(test)]
    pub fn apply_sync(&mut self, value: &Value) {
        self.player = parse_screens(value.get("player"));
        self.menu = parse_screens(value.get("menu"));
        self.belt = parse_screens(value.get("belt"));
        self.life = parse_screens(value.get("life"));
    }

    /// Id fresco `ui_N`, sin colisionar con las pantallas ya existentes.
    pub fn next_id(&self) -> String {
        self.next_id_with_prefix("ui_")
    }

    /// Fresh inventory id (`inv_N`); the prefix is what keeps an inventory an
    /// inventory even when it is renamed or duplicated.
    pub fn next_inventory_id(&self) -> String {
        self.next_id_with_prefix(
            rai_engine_core::editor_defaults::player_ui::INVENTORY_SCREEN_ID_PREFIX,
        )
    }

    fn next_id_with_prefix(&self, prefix: &str) -> String {
        let max = self
            .all()
            .filter_map(|screen| screen.id.strip_prefix(prefix))
            .filter_map(|number| number.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        format!("{prefix}{}", max + 1)
    }
}

fn parse_screens(value: Option<&Value>) -> Vec<UiScreenEntry> {
    value
        .and_then(Value::as_array)
        .map(|screens| {
            screens
                .iter()
                .filter_map(|screen| {
                    let id = screen.get("id")?.as_str()?.to_string();
                    let name = screen
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(&id)
                        .to_string();
                    Some(UiScreenEntry {
                        id,
                        name,
                        script_rhai: screen
                            .get("script_rhai")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        scene_id: screen
                            .get("scene_id")
                            .and_then(Value::as_u64)
                            .and_then(|id| u32::try_from(id).ok()),
                        open_sound: screen
                            .get("open_sound")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        back_sound: screen
                            .get("back_sound")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        open_key: screen
                            .get("open_key")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn applies_player_and_menu_screens_from_sync() {
        let mut lists = UiScreenLists::default();
        lists.apply_sync(&json!({
            "player": [
                { "id": "hud-1", "name": "HUD principal" },
                { "id": "hud-2", "name": "HUD secundario" }
            ],
            "menu": [
                { "id": "menu-1", "name": "Menu pausa", "script_rhai": "fn on_ui_start() {}", "open_key": "ESC" },
                { "id": "menu-inventory", "name": "Inventory", "open_key": "TAB" }
            ]
        }));

        assert_eq!(lists.player.len(), 2);
        assert_eq!(lists.player[0].id, "hud-1");
        assert_eq!(lists.player[0].name, "HUD principal");
        assert_eq!(lists.menu.len(), 2);
        assert_eq!(lists.menu[0].id, "menu-1");
        assert_eq!(lists.menu[0].script_rhai, "fn on_ui_start() {}");
        assert_eq!(lists.menu[0].open_key, "ESC");
        assert_eq!(lists.menu[1].open_key, "TAB");
    }

    #[test]
    fn demo_settings_menu_script_compiles() {
        let mut engine = rai_engine_core::scripting::ScriptEngine::new(
            rai_engine_core::scripting::ScriptEngineProfile::Engine3d,
        )
        .expect("script engine");
        engine
            .load_ui_script(
                rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID,
                DEMO_SETTINGS_MENU_SCRIPT,
            )
            .expect("demo settings script must compile");
    }

    #[test]
    fn screen_scope_is_read_back_from_the_project() {
        let mut lists = UiScreenLists::default();
        lists.apply_sync(&json!({
            "player": [{ "id": "ui_1", "scene_id": 2 }, { "id": "ui_2" }]
        }));
        assert_eq!(lists.player[0].scene_id, Some(2));
        assert_eq!(lists.player[1].scene_id, None);
    }

    #[test]
    fn next_id_skips_existing_screens() {
        let mut lists = UiScreenLists::default();
        lists.apply_sync(&json!({
            "player": [{ "id": "ui_1" }, { "id": "ui_3" }],
            "menu": [{ "id": "ui_2" }]
        }));
        assert_eq!(lists.next_id(), "ui_4");
    }
}
