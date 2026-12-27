//! Catálogo de pantallas Player UI y pantalla activa en play.

use crate::engine2d::engine::UndoAction;
use crate::engine2d::ipc;

rai_engine_core::player_ui_screens_impl!(crate::engine2d::engine::State, ipc);
rai_engine_core::player_ui_scope_impl!(crate::engine2d::engine::State, ipc, UndoAction);
rai_engine_core::player_ui_templates_impl!(crate::engine2d::engine::State);
