//! HUD Player UI por defecto en proyectos 2D.

use rai_engine_core::editor_defaults::player_ui::{
    DEFAULT_2D_PLAYER_UI_SCREEN_ID, DEFAULT_2D_PLAYER_UI_SCREEN_NAME,
};

use crate::engine2d::engine::State;
use crate::engine2d::ipc::{PlayerUiScreenInfo, SaveUiScreenSnapshot};

rai_engine_core::impl_player_ui_default_hud!(State, 1u32);

impl State {
    /// Pantalla HUD vac�a si el proyecto 2D a�n no tiene Player UI (idempotente).
    /// En la pantalla por defecto ya existente se garantiza adem�s una barra
    /// de vida arriba a la izquierda si no hay ninguna (idempotente por
    /// presencia: si el usuario la borra a mano, el siguiente `ensure` la
    /// recrea). La misma pantalla por defecto garantiza el cintur�n
    /// (`belt_*`) y el proyecto garantiza la pantalla de men� �Inventory�
    /// (plantilla de inventario, `open_key` TAB), tambi�n por presencia.
    pub fn ensure_default_player_ui(&mut self) {
        let key = format!("player:{DEFAULT_2D_PLAYER_UI_SCREEN_ID}");
        let fresh = self.player_ui_player_screen_names.is_empty();

        if fresh {
            self.player_ui_player_screen_names.insert(
                DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
                DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
            );
            self.player_ui_active_player_screen_id =
                Some(DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string());
        }

        let default_screen_exists = fresh
            || self
                .player_ui_player_screen_names
                .contains_key(DEFAULT_2D_PLAYER_UI_SCREEN_ID);
        if default_screen_exists {
            self.ensure_default_belt(&key);
        }
        self.ensure_default_inventory_menu();
        if default_screen_exists {
            self.ensure_default_life_bar(&key);
        }
    }
}

pub fn default_2d_project_ui_screens_info() -> Vec<PlayerUiScreenInfo> {
    vec![PlayerUiScreenInfo {
        id: DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
        name: DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
        active: true,
        enabled: true,
        script_rhai: String::new(),
        open_key: String::new(),
    }]
}

/// Pantalla de men� �Inventory� por defecto para el evento de proyecto
/// nuevo sin `.save` (mismo id/nombre/tecla que garantiza el `ensure`).
pub fn default_2d_project_menu_screens_info() -> Vec<SaveUiScreenSnapshot> {
    use rai_engine_core::editor_defaults::player_ui::{
        DEFAULT_INVENTORY_MENU_SCREEN_ID, DEFAULT_INVENTORY_MENU_SCREEN_NAME,
        DEFAULT_INVENTORY_OPEN_KEY,
    };
    vec![SaveUiScreenSnapshot {
        id: DEFAULT_INVENTORY_MENU_SCREEN_ID.to_string(),
        name: DEFAULT_INVENTORY_MENU_SCREEN_NAME.to_string(),
        active: false,
        enabled: true,
        script_rhai: String::new(),
        open_key: DEFAULT_INVENTORY_OPEN_KEY.to_string(),
    }]
}
