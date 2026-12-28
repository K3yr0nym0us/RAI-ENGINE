//! Ensamblado del `manifest.json` de un proyecto.
//!
//! Combina el snapshot de la escena activa que exporta el motor con el
//! estado del editor (escenas inactivas, blueprints, `entityMeta`, UI e
//! idioma).

mod build;
mod entity;
mod models;
mod template;
#[cfg(test)]
mod tests;

pub use build::supersedes_tab;
pub use build::{ManifestInput, build_manifest};
#[cfg(test)]
pub(in crate::editor::save::manifest) use models::build_resources_models;
