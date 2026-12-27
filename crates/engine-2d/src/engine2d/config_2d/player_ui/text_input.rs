//! Cuadros de texto HUD (pantalla NDC) durante edición de UI del jugador.

use rai_engine_core::player_ui::game_menu::GameMenuHost;
rai_engine_core::impl_player_ui_text_input! {
    crate::engine2d::config_2d::player_ui,
    crate::engine2d::ipc,
    crate::engine2d::engine::State
}
