//! Catálogo de pantallas Player UI y pantalla activa en play.

use crate::engine3d::ipc;

rai_engine_core::player_ui_screens_impl!(crate::engine3d::engine::State, ipc);
rai_engine_core::player_ui_templates_impl!(crate::engine3d::engine::State);
