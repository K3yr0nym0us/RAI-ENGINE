//! Cuadros de texto HUD (pantalla NDC) durante edición de UI del jugador.

use rai_engine_core::player_ui::game_menu::GameMenuHost;
rai_engine_core::impl_player_ui_text_input! {
    crate::engine3d::config_3d::player_ui,
    crate::engine3d::ipc,
    crate::engine3d::engine::State
}
