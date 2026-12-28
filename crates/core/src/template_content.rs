//! What the demo template put in the world of a new project.
//!
//! It is shown and editable during that session but never written to the
//! project. Entities are told apart by scene and id, so a copy or a paste of
//! one is the user's own content.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateContent {
    /// `(scene id, entity id)` of every inserted world object.
    #[serde(default)]
    pub entities: BTreeSet<(u64, u64)>,
    /// Sprites the template added to the library.
    #[serde(default)]
    pub sprites: BTreeSet<String>,
    /// World background image of the template.
    #[serde(default)]
    pub background: Option<String>,
}

impl TemplateContent {
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty() && self.sprites.is_empty() && self.background.is_none()
    }
}
