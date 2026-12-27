//! Glue engine-2D <-> HUD egui compartido (`rai-engine-player-ui`).
//!
//! El snapshot/dibujo/widgets viven en el crate compartido; aqui solo queda el
//! enlace del `State` del motor (trait + glue de input/render/outcome).

use crate::engine2d::engine::State;
use rai_engine_core::player_ui::game_menu::GameMenuHost;

rai_engine_player_ui::impl_hud_snapshot_source!(State);
rai_engine_player_ui::impl_egui_hud_glue!(State, gpu(|s| s.vulkan2d.gpu()), extra_common_play);
