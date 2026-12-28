//! HUD Player UI por defecto en proyectos 2D.

use rai_engine_core::editor_defaults::player_ui::{
    DEFAULT_2D_PLAYER_UI_SCREEN_ID, DEFAULT_2D_PLAYER_UI_SCREEN_NAME, DEFAULT_3D_MENU_SCREEN_ID,
    DEFAULT_3D_MENU_SCREEN_NAME,
};
use rai_engine_core::player_ui::game_menu::default_game_menu;

use crate::engine2d::engine::State;
use crate::engine2d::ipc::{PlayerUiScreenInfo, SaveUiScreenSnapshot};

rai_engine_core::impl_player_ui_default_hud!(State, 1u32);

impl State {
    /// HUD screen, belt, life bar and `Inventory` menu of a new 2D project.
    /// Never called when a saved project is loaded.
    pub fn seed_default_player_ui(&mut self) {
        if self.player_ui_player_screen_names.is_empty() {
            self.player_ui_player_screen_names.insert(
                DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
                DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
            );
            self.player_ui_active_player_screen_id =
                Some(DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string());
            self.ui_scopes.current.hud = self.player_ui_active_player_screen_id.clone();
        }
        self.seed_default_overlays();
        self.seed_default_inventory_menu();
        self.seed_default_2d_ui_menu();
    }
}

impl State {
    /// The game menu of a new project: ordinary elements the editor restyles,
    /// moves or deletes; the engine supplies their behaviour.
    fn seed_default_2d_ui_menu(&mut self) {
        let key = format!("menu:{DEFAULT_3D_MENU_SCREEN_ID}");
        let has_content = self
            .player_ui_text_boxes
            .get(&key)
            .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_buttons
                .get(&key)
                .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_images
                .get(&key)
                .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_objects
                .get(&key)
                .is_some_and(|list| !list.is_empty());
        if has_content {
            return;
        }
        let buttons = default_game_menu(self.player_ui_text_next_id.max(1), true);
        let next_id = buttons.iter().map(|button| button.id + 1).max();
        self.player_ui_text_next_id = next_id.unwrap_or(self.player_ui_text_next_id);
        self.player_ui_buttons.insert(key, buttons);
    }
}

pub fn default_2d_project_ui_screens_info() -> Vec<PlayerUiScreenInfo> {
    vec![PlayerUiScreenInfo {
        id: DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
        name: DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
        script_rhai: String::new(),
        open_key: String::new(),
        open_sound: String::new(),
        back_sound: String::new(),
        scene_id: None,
    }]
}

/// Pantalla de men� �Inventory� por defecto para el evento de proyecto
/// nuevo sin proyecto (mismo id/nombre/tecla que garantiza el `ensure`).
pub fn default_2d_project_menu_screens_info() -> Vec<SaveUiScreenSnapshot> {
    use rai_engine_core::editor_defaults::player_ui::{
        DEFAULT_INVENTORY_MENU_SCREEN_ID, DEFAULT_INVENTORY_MENU_SCREEN_NAME,
        DEFAULT_INVENTORY_MENU_SCRIPT, DEFAULT_INVENTORY_OPEN_KEY,
    };
    let settings = SaveUiScreenSnapshot {
        id: DEFAULT_3D_MENU_SCREEN_ID.to_string(),
        name: DEFAULT_3D_MENU_SCREEN_NAME.to_string(),
        script_rhai: String::new(),
        open_key: "ESC".to_string(),
        open_sound: String::new(),
        back_sound: String::new(),
        scene_id: None,
    };
    vec![
        settings,
        SaveUiScreenSnapshot {
            id: DEFAULT_INVENTORY_MENU_SCREEN_ID.to_string(),
            name: DEFAULT_INVENTORY_MENU_SCREEN_NAME.to_string(),
            script_rhai: DEFAULT_INVENTORY_MENU_SCRIPT.to_string(),
            open_key: DEFAULT_INVENTORY_OPEN_KEY.to_string(),
            open_sound: String::new(),
            back_sound: String::new(),
            scene_id: None,
        },
    ]
}
