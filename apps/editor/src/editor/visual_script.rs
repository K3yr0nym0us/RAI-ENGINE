//! Modelo canónico del editor visual de lógica (Level/Entity Blueprint).
//!
//! Es el espejo en Rust de `src/renderer/src/visualScripting/`: el documento
//! serializado es exactamente el mismo `VisualGraphDocument` que usaba React
//! Flow, de modo que los `.save` siguen siendo compatibles en ambos sentidos.
//! El grafo en memoria es un `egui_snarl::Snarl<VisualNode>`.

pub(crate) mod compile;
mod document;
mod model;
mod state;
#[cfg(test)]
mod tests;
mod variables;
pub(crate) mod viewer;

pub(crate) use document::{GraphDocument, chrono_stamp};
pub(crate) use egui_snarl::NodeId;
pub(crate) use model::{
    GraphContext, NodeCategory, NodeData, NodeKind, Pin, VisualNode, node_summary, pin_layout,
};
pub(crate) use state::{VisualScriptState, load_document};
pub(crate) use variables::{
    SceneEntity, VariableGroup, VariableItem, animation_names_for, scene_entities, variable_groups,
};
