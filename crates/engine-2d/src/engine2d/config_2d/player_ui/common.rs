//! Elementos comunes HUD (text input, range, select, radio): alta/baja,
//! importaci�n desde save y listas para el evento del editor.
//!
//! En 2D no hay sistema de men� en play: estos elementos se renderizan con
//! su estado guardado (valor/opci�n inicial) y su interacci�n queda
//! pendiente del sistema de men� 2D, igual que hover/pressed en botones.

rai_engine_core::impl_player_ui_common!(crate::engine2d::engine::State, crate::engine2d::ipc);
