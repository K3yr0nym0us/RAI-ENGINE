//! Model library commands.

use serde::Deserialize;

use super::defaults::*;

pub(super) const COMMANDS: &[&str] = &[
    "spawn_cached_model",
    "spawn_model_pack",
    "load_model_asset",
    "analyze_model_asset",
    "remove_model_asset",
    "get_models_list",
    "render_model_thumbnail",
    "globalize_model",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ModelsCommand {
    SpawnCachedModel {
        model_id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        position: [f32; 3],
        #[serde(default = "default_unit_quat")]
        rotation: [f32; 4],
        #[serde(default = "default_unit_scale")]
        scale: [f32; 3],
        #[serde(default)]
        entity_category: Option<String>,
        #[serde(default)]
        blueprint_id: Option<String>,
        #[serde(default)]
        physics_enabled: Option<bool>,
        #[serde(default)]
        physics_type: Option<String>,
        /// Collision flag (same as set_entity_colision); omitted keeps the default.
        #[serde(default)]
        collision: Option<bool>,
        /// Optional interaction setup (same fields as set_interactable).
        #[serde(default)]
        interactable: Option<Box<crate::engine3d::ipc::InteractableConfig>>,
    },
    LoadModelAsset {
        path: String,
        name: String,
        #[serde(default)]
        category: Option<String>,
        /// Variantes detectadas: cada grupo se hornea como modelo independiente.
        #[serde(default)]
        groups: Option<Vec<crate::engine3d::ipc::ModelImportGroup>>,
    },
    /// Analiza un modelo estático y devuelve piezas/grupos candidatos.
    AnalyzeModelAsset {
        path: String,
        name: Option<String>,
        #[serde(default)]
        category: Option<String>,
    },
    RemoveModelAsset {
        model_id: String,
    },
    GetModelsList,
    /// Renderiza una miniatura RGBA de un modelo de la biblioteca en un target
    /// fuera de pantalla. La respuesta llega como `EngineEvent::ModelThumbnail`.
    RenderModelThumbnail {
        model_id: String,
        size: u32,
        request_id: u64,
    },
    /// Convierte un modelo de la escena actual en recurso global: deja de estar
    /// atado a su escena y se mantiene disponible en todas.
    GlobalizeModel {
        model_id: String,
    },
    /// Spawns all parts of a bundled model pack as separate entities.
    SpawnModelPack {
        model_id: String,
        #[serde(default)]
        position: [f32; 3],
    },
}
