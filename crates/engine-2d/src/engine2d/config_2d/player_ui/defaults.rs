//! HUD Player UI por defecto en proyectos 2D.

use rai_engine_core::editor_defaults::player_ui::{
    DEFAULT_2D_PLAYER_UI_SCREEN_ID, DEFAULT_2D_PLAYER_UI_SCREEN_NAME,
};

use crate::engine2d::engine::State;
use crate::engine2d::ipc::PlayerUiScreenInfo;

impl State {
    /// Pantalla HUD vacía si el proyecto 2D aún no tiene Player UI (idempotente).
    pub fn ensure_default_player_ui(&mut self) {
        if !self.player_ui_player_screen_names.is_empty() {
            return;
        }

        self.player_ui_player_screen_names.insert(
            DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
            DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
        );
        self.player_ui_active_player_screen_id = Some(DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string());
    }
}

pub fn default_2d_project_ui_screens_info() -> Vec<PlayerUiScreenInfo> {
    vec![PlayerUiScreenInfo {
        id: DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
        name: DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
        active: true,
        script_rhai: String::new(),
        open_key: String::new(),
    }]
}
