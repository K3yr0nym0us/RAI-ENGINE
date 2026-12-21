//! Elementos comunes HUD (text input, range, select, radio): alta/baja,
//! importaci�n desde save y listas para el evento del editor.
//!
//! La interacci�n en play (foco/tecleo/arrastre) vive en el pase egui
//! (`egui_hud.rs`) reutilizando el sistema de men� 3D; en 2D no hay men� y
//! estos elementos se renderizan con su estado guardado (misma asimetr�a
//! que hover/pressed).

rai_engine_core::impl_player_ui_common!(crate::engine3d::engine::State, crate::engine3d::ipc);
