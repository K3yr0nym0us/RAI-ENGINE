//! Barras de vida HUD (alta/baja, importaci�n, exportaci�n, lista para el
//! editor y da�o/curaci�n por `key` desde scripts Rhai).
//!
//! La vida vive en el propio `PlayerUiLifeBar::current_health`: en edici�n es
//! el valor inicial persistido; en play lo mutan `damage_life`/`heal_life`/
//! `set_life` (clamp `0..=max` siempre, v�a los m�todos puros del core). Sin
//! sistema de muerte/respawn: a 0 la barra simplemente queda vac�a. El
//! dibujo en play/preview va por el HUD egui (`hud.rs` / `egui_hud.rs`).

rai_engine_core::impl_player_ui_life!(crate::engine2d::engine::State, crate::engine2d::ipc);
