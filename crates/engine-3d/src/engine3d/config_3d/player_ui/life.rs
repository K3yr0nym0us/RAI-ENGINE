//! Barras de vida HUD (alta/baja, importación, exportación y lista para el
//! editor). La vida es un valor global del proyecto (`PlayerLife`): las barras
//! solo la muestran.

rai_engine_core::impl_player_ui_life!(crate::engine3d::engine::State, crate::engine3d::ipc);
