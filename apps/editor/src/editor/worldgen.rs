//! Estado de la ventana nativa del generador de mundo.
//!
//! Toda la configuración vive en Rust: límites de la UI, reparto de biomas,
//! JSON camelCase de `WorldGenConfig` y seguimiento de los eventos del motor
//! (`world_gen_*`).

mod biomes;
mod catalog;
mod panel;
mod state;

pub use biomes::*;
pub use catalog::*;
pub use panel::*;
pub use state::*;

#[cfg(test)]
mod tests;
