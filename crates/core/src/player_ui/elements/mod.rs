//! Macros que generan la l�gica compartida de elementos Player UI en cada motor.
//!
//! Los motores 2D/3D mantienen wrappers finos (config_2d/player_ui/*.rs) que
//! invocan estas macros. La l�gica vive aqu� para evitar duplicaci�n; el macro se
//! expande en el crate del motor, por lo que super::config, super::hud_layers,
//! super::edit, super::ndc_draw y los campos pub(crate) de State resuelven
//! en el contexto del motor.

mod button;
mod common;
mod image;
mod life;
mod object;
