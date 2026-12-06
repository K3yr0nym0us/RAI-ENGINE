//! Importación de modelos con varias variantes internas.
//!
//! El editor pide al motor un análisis del archivo; si detecta más de un grupo
//! abre la modal para confirmar nombres, categorías y agrupación antes de
//! hornear cada variante como `.raiasset` independiente.

use serde_json::{Value, json};

use crate::editor::app::EditorApp;

#[derive(Debug, Clone, Default)]
pub struct PendingModelImport {
    pub path: String,
    pub name: String,
    pub category: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModelSplitRow {
    pub index: u32,
    pub name: String,
    pub node: String,
    pub material: Option<String>,
    pub triangles: u64,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub include: bool,
    pub variant: String,
}

#[derive(Debug, Clone, Default)]
pub struct ModelSplitState {
    pub pending: Option<PendingModelImport>,
    pub open: bool,
    pub path: String,
    pub base_name: String,
    pub default_category: Option<String>,
    pub rows: Vec<ModelSplitRow>,
    /// Categoría elegida por nombre de variante.
    pub categories: std::collections::BTreeMap<String, Option<String>>,
    pub error: Option<String>,
    /// Alto real medido por la ventana nativa; la modal se ajusta a él.
    pub content_height: f32,
}

impl ModelSplitState {
    fn clear_modal(&mut self) {
        self.open = false;
        self.pending = None;
        self.rows.clear();
        self.categories.clear();
        self.error = None;
        self.content_height = 0.0;
    }
}

impl EditorApp {
    /// Analiza el archivo antes de importarlo. Si no hay varias variantes, el
    /// evento de respuesta dispara la importación normal.
    pub fn request_model_import(&mut self, path: String, name: String, category: Option<String>) {
        self.model_split.pending = Some(PendingModelImport {
            path: path.clone(),
            name: name.clone(),
            category: category.clone(),
        });
        self.send_engine(json!({
            "cmd": "analyze_model_asset",
            "path": path,
            "name": name,
            "category": category,
        }));
        self.push_log(format!("[Recursos] Analizando «{name}»…"), false);
    }

    pub fn handle_model_split_analysis(&mut self, event: &Value) {
        let path = event
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let Some(pending) = self.model_split.pending.clone() else {
            return;
        };
        if pending.path != path {
            return;
        }
        let failed = event.get("error").and_then(Value::as_str);
        if let Some(error) = failed {
            self.push_log(
                format!("[Recursos] No se pudo analizar «{}»: {error}", pending.name),
                true,
            );
            self.import_model_whole(pending);
            return;
        }

        let static_model = event
            .get("static_model")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let parts = event
            .get("parts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let groups: Vec<Vec<u32>> = event
            .get("groups")
            .and_then(Value::as_array)
            .map(|groups| {
                groups
                    .iter()
                    .filter_map(|group| {
                        group.as_array().map(|values| {
                            values
                                .iter()
                                .filter_map(Value::as_u64)
                                .map(|value| value as u32)
                                .collect()
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        if !static_model || parts.len() < 2 || groups.len() <= 1 {
            self.import_model_whole(pending);
            return;
        }

        let mut rows: Vec<ModelSplitRow> = parts
            .iter()
            .filter_map(|part| {
                Some(ModelSplitRow {
                    index: part.get("index")?.as_u64()? as u32,
                    name: part.get("name")?.as_str()?.to_string(),
                    node: part
                        .get("node")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    material: part
                        .get("material")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    triangles: part.get("triangles").and_then(Value::as_u64).unwrap_or(0),
                    min: array3(part.get("min")),
                    max: array3(part.get("max")),
                    include: true,
                    variant: String::new(),
                })
            })
            .collect();
        if rows.is_empty() {
            self.import_model_whole(pending);
            return;
        }

        // Cada grupo sugerido recibe un nombre por defecto editable.
        for (group_index, group) in groups.iter().enumerate() {
            let label = format!("{} {}", pending.name, group_index + 1);
            for index in group {
                if let Some(row) = rows.iter_mut().find(|row| row.index == *index) {
                    row.variant = label.clone();
                }
            }
        }
        let fallback = format!("{} 1", pending.name);
        for row in &mut rows {
            if row.variant.trim().is_empty() {
                row.variant = fallback.clone();
            }
        }
        rows.sort_by(|a, b| {
            a.variant
                .cmp(&b.variant)
                .then_with(|| a.index.cmp(&b.index))
        });

        self.model_split.open = true;
        self.model_split.path = pending.path.clone();
        self.model_split.base_name = pending.name.clone();
        self.model_split.default_category = pending.category.clone();
        self.model_split.rows = rows;
        self.model_split.error = None;
        self.model_split.categories.clear();
        self.model_split.content_height = 0.0;
        self.ensure_variant_categories();
    }

    /// Rellena la categoría por defecto de cada variante visible.
    pub fn ensure_variant_categories(&mut self) {
        let labels: Vec<String> = self
            .model_split
            .rows
            .iter()
            .filter(|row| row.include && !row.variant.trim().is_empty())
            .map(|row| row.variant.trim().to_string())
            .collect();
        let default_category = self.model_split.default_category.clone();
        for label in labels {
            self.model_split
                .categories
                .entry(label)
                .or_insert_with(|| default_category.clone());
        }
    }

    pub fn import_model_whole(&mut self, pending: PendingModelImport) {
        let command = json!({
            "cmd": "load_model_asset",
            "path": pending.path,
            "name": pending.name,
            "category": pending.category,
        });
        self.send_engine(command);
        self.push_log(format!("[Recursos] Importando «{}»…", pending.name), false);
        self.model_split.clear_modal();
    }

    pub fn import_model_variants(&mut self) {
        if !self.model_split.open {
            return;
        }
        self.ensure_variant_categories();
        let mut groups: Vec<(String, Vec<u32>)> = Vec::new();
        for row in &self.model_split.rows {
            if !row.include || row.variant.trim().is_empty() {
                continue;
            }
            if let Some((_, parts)) = groups
                .iter_mut()
                .find(|(name, _)| name == row.variant.trim())
            {
                parts.push(row.index);
            } else {
                groups.push((row.variant.trim().to_string(), vec![row.index]));
            }
        }
        if groups.is_empty() {
            self.model_split.error = Some("Select at least one part".to_string());
            return;
        }
        let payload: Vec<Value> = groups
            .iter()
            .map(|(name, parts)| {
                json!({
                    "name": name,
                    "category": self.model_split.categories.get(name).cloned().flatten(),
                    "parts": parts,
                })
            })
            .collect();
        self.send_engine(json!({
            "cmd": "load_model_asset",
            "path": self.model_split.path,
            "name": self.model_split.base_name,
            "category": self.model_split.default_category,
            "groups": payload,
        }));
        self.push_log(
            format!(
                "[Recursos] Importando {} variantes de «{}»…",
                groups.len(),
                self.model_split.base_name
            ),
            false,
        );
        self.model_split.clear_modal();
    }

    pub fn cancel_model_split(&mut self) {
        self.model_split.clear_modal();
    }
}

fn array3(value: Option<&Value>) -> [f32; 3] {
    value
        .and_then(Value::as_array)
        .map(|values| {
            let mut out = [0.0; 3];
            for (index, value) in values.iter().take(3).enumerate() {
                out[index] = value.as_f64().unwrap_or(0.0) as f32;
            }
            out
        })
        .unwrap_or([0.0; 3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;

    fn pending(path: &str) -> PendingModelImport {
        PendingModelImport {
            path: path.to_string(),
            name: "pack".to_string(),
            category: Some("environment".to_string()),
        }
    }

    fn part(index: u32) -> serde_json::Value {
        json!({
            "index": index,
            "name": format!("part {index}"),
            "node": format!("node {index}"),
            "triangles": 12,
            "min": [0.0, 0.0, 0.0],
            "max": [1.0, 1.0, 1.0]
        })
    }

    #[test]
    fn multi_group_analysis_opens_modal_with_default_categories() {
        let mut app = EditorApp::new(Cli::default());
        app.model_split.pending = Some(pending("C:/models/pack.glb"));
        app.handle_model_split_analysis(&json!({
            "event": "model_split_analysis",
            "path": "C:/models/pack.glb",
            "static_model": true,
            "parts": [part(0), part(1), part(2)],
            "groups": [[0], [1, 2]]
        }));
        assert!(app.model_split.open);
        assert_eq!(app.model_split.rows.len(), 3);
        let mut labels: Vec<String> = Vec::new();
        for row in &app.model_split.rows {
            if !labels.contains(&row.variant) {
                labels.push(row.variant.clone());
            }
        }
        assert_eq!(labels.len(), 2);
        for label in labels {
            assert_eq!(
                app.model_split.categories.get(&label),
                Some(&Some("environment".to_string()))
            );
        }
    }

    #[test]
    fn single_group_analysis_falls_back_to_whole_import() {
        let mut app = EditorApp::new(Cli::default());
        app.model_split.pending = Some(pending("C:/models/pack.glb"));
        app.handle_model_split_analysis(&json!({
            "event": "model_split_analysis",
            "path": "C:/models/pack.glb",
            "static_model": true,
            "parts": [part(0)],
            "groups": [[0]]
        }));
        assert!(!app.model_split.open);
        let commands = app.pending_engine.borrow();
        let last = commands.last().expect("import command");
        assert_eq!(
            last.get("cmd").and_then(Value::as_str),
            Some("load_model_asset")
        );
        assert!(last.get("groups").is_none());
    }
}
