use std::collections::BTreeSet;

use serde_json::Value;

use super::document::GraphDocument;
use super::model::GraphContext;

/// Estado de la ventana nativa del editor de nodos.
pub(crate) struct VisualScriptState {
    pub(crate) open: bool,
    pub(crate) context: GraphContext,
    pub(crate) scene_id: Option<u64>,
    pub(crate) entity_id: Option<u64>,
    pub(crate) scene_name: String,
    pub(crate) entity_name: String,
    pub(crate) doc: GraphDocument,
    pub(crate) error: Option<String>,
    pub(crate) seq: u64,
    /// El snapshot de React puede llegar después de abrir la ventana.
    pub(crate) loaded: bool,
    /// Acordeones abiertos del panel de variables.
    pub(crate) open_groups: BTreeSet<String>,
    /// Id canónico del nodo seleccionado (alimenta el inspector derecho).
    pub(crate) selected: Option<String>,
    /// Si se abre desde un tooltip, id del tooltip al que guardar el grafo.
    pub(crate) tooltip_target: Option<String>,
    /// Nombre del tooltip al que guardar el grafo.
    pub(crate) tooltip_name: String,
}

impl Default for VisualScriptState {
    fn default() -> Self {
        Self {
            open: false,
            context: GraphContext::Scene,
            scene_id: None,
            entity_id: None,
            scene_name: String::new(),
            entity_name: String::new(),
            doc: GraphDocument::empty(GraphContext::Scene, None, None),
            error: None,
            seq: 0,
            loaded: false,
            open_groups: BTreeSet::new(),
            selected: None,
            tooltip_target: None,
            tooltip_name: String::new(),
        }
    }
}

/// Construye el documento y los títulos a partir del último snapshot recibido.
pub(crate) fn load_document(
    app: &crate::editor::app::EditorApp,
) -> (GraphDocument, String, String) {
    let context = app.visual_script.context;
    let scene_id = app.visual_script.scene_id;
    let entity_id = app.visual_script.entity_id;

    let mut scene_name = String::new();
    let mut entity_name = String::new();
    // Al abrir desde un tooltip, el grafo vive en la definición del tooltip.
    if let Some(tooltip_id) = app.visual_script.tooltip_target.as_deref() {
        let graph_value = app
            .project_state
            .interaction_tooltips
            .iter()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(tooltip_id))
            .and_then(|item| item.get("action_ref_graph"));
        return (
            GraphDocument::from_json(graph_value, context, scene_id, entity_id),
            String::new(),
            app.visual_script.tooltip_name.clone(),
        );
    }
    let graph_value = match context {
        GraphContext::Scene => app
            .project_state
            .scenes
            .iter()
            .find(|scene| {
                scene_id.is_some_and(|id| scene.get("id").and_then(Value::as_u64) == Some(id))
            })
            .and_then(|scene| {
                scene_name = scene
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                scene.get("visualGraph")
            }),
        GraphContext::Entity => {
            entity_name = entity_id
                .and_then(|id| app.project_state.entity_meta_for(id))
                .and_then(|meta| meta.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if entity_name.is_empty() {
                entity_name = app
                    .selected_entity
                    .as_ref()
                    .map(|selected| selected.name.clone())
                    .unwrap_or_default();
            }
            entity_id
                .and_then(|id| app.project_state.entity_meta_for(id))
                .and_then(|meta| meta.get("visualGraph"))
        }
    };

    (
        GraphDocument::from_json(graph_value, context, scene_id, entity_id),
        scene_name,
        entity_name,
    )
}

// ---------------------------------------------------------------------------
