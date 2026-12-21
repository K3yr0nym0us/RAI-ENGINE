//! Secci�n �Entorno y part�culas� del sidebar derecho (F5).
//!
//! Dropdown de clima global (ninguno/lluvia/nieve/niebla) + intensidad, y lista de
//! emisores de escena con alta/edici�n (modal nativa `particles_config_modal`) y baja.
//! Sigue el patr�n del sidebar: el cuerpo solo acumula [`WorldAction`] y `apply_action`
//! env�a los comandos al motor cuando termina de dibujar. Los sliders usan el widget
//! pintado a mano de la app (`widgets::range_slider`), igual que el resto de secciones.

mod body;
mod config;
mod state;

pub(super) use body::particles_body;
pub(crate) use config::{
    FieldRange, MATERIAL_OPTIONS, emitter_command_for, field_mask, field_ranges, preset_values,
};
pub(crate) use state::EmitterRow;
pub use state::ParticlesUiState;
pub(crate) use state::next_ui_id;

#[cfg(test)]
mod tests;
