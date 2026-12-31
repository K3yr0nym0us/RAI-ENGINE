//! Compact per-entity material summary for `get_entity` and `list_entities`.

use serde_json::{Value, json};

/// Read-only material view built from the engine `entity_list` item:
/// - figure: texture, color and texture_repeat;
/// - merged entity: deduplicated, capped materials with their stable index;
/// - imported model: its model reference (materials belong to the model).
pub(crate) fn entity_material(entity: &Value) -> Value {
    let merged = entity
        .get("merged")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if merged {
        let materials = entity
            .get("materials")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = entity
            .get("material_count")
            .and_then(Value::as_u64)
            .unwrap_or(materials.len() as u64);
        return json!({
            "kind": "merged",
            "materials": materials,
            "total": total,
            "truncated": total > materials.len() as u64,
        });
    }
    if let Some(shape) = entity.get("box_shape").and_then(Value::as_object) {
        let texture = shape
            .get("texture")
            .or_else(|| shape.get("texture_path"))
            .cloned()
            .unwrap_or(Value::Null);
        let color = shape.get("color").cloned().unwrap_or(Value::Null);
        let repeat = shape
            .get("texture_repeat")
            .cloned()
            .unwrap_or_else(|| json!([1.0, 1.0]));
        return json!({
            "kind": "figure",
            "texture": texture,
            "color": color,
            "texture_repeat": repeat,
        });
    }
    if let Some(model) = entity
        .get("model_path")
        .and_then(Value::as_str)
        .filter(|path| !path.trim().is_empty())
    {
        return json!({
            "kind": "imported_model",
            "model": model,
            "editable": false,
        });
    }
    json!({ "kind": "none" })
}

#[cfg(test)]
mod tests {
    use super::entity_material;
    use serde_json::json;

    #[test]
    fn figure_reports_texture_color_and_repeat() {
        let entity = json!({
            "merged": false,
            "box_shape": {
                "shape": "cube",
                "texture": "library:stone",
                "color": [1.0, 0.5, 0.25, 1.0],
                "texture_repeat": [2.0, 3.0]
            }
        });
        let material = entity_material(&entity);
        assert_eq!(material["kind"], "figure");
        assert_eq!(material["texture"], "library:stone");
        assert_eq!(material["color"], json!([1.0, 0.5, 0.25, 1.0]));
        assert_eq!(material["texture_repeat"], json!([2.0, 3.0]));
    }

    #[test]
    fn merged_reports_capped_materials_with_stable_index() {
        let entity = json!({
            "merged": true,
            "materials": [
                {"index": 0, "texture": "library:brick", "color": [1.0, 1.0, 1.0, 1.0], "texture_repeat": [1.0, 1.0]},
                {"index": 1, "color": [0.2, 0.3, 0.4, 1.0], "texture_repeat": [1.0, 1.0]}
            ],
            "material_count": 20
        });
        let material = entity_material(&entity);
        assert_eq!(material["kind"], "merged");
        assert_eq!(material["materials"][1]["index"], 1);
        assert_eq!(material["materials"][1]["texture"], json!(null));
        assert_eq!(material["total"], 20);
        assert_eq!(material["truncated"], true);
    }

    #[test]
    fn imported_model_reports_what_is_knowable() {
        let material = entity_material(&json!({
            "merged": false,
            "model_path": "model_door"
        }));
        assert_eq!(material["kind"], "imported_model");
        assert_eq!(material["model"], "model_door");
        assert_eq!(material["editable"], false);
    }
}
