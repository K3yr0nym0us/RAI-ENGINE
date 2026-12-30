//! Confirmación nativa para convertir una entidad en blueprint.
//!
//! El botón del inspector guarda un [`ConvertBlueprintDraft`] y cierra la
//! ventana de propiedades; el host abre esta modal aparte. Confirmar crea el
//! blueprint y enlaza la entidad (`entityMeta[id].blueprintId`); cancelar
//! vuelve al inspector sin cambios.

use egui::RichText;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::entity_properties::ConvertBlueprintDraft;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Icono de «Convert to Blueprint», compartido por el botón del inspector y
/// el botón principal de esta confirmación: el glifo Phosphor de blueprint
/// (plano de construcción), en vez del cuadrado genérico anterior.
pub(crate) const CONVERT_BLUEPRINT_ICON: &str = icons::BLUEPRINT;

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let Some(draft) = app.entity_properties.convert_blueprint.clone() else {
        return;
    };
    let locale = app.cli.locale;
    let mut confirm = false;

    // Sin título interior: el marco de la ventana ya muestra
    // «Convert to Blueprint» (título de `NativeModal::ConvertToBlueprint`).
    ui_kit::modal_panel(ui, |ui| {
        if draft.entity_ids.len() > 1 {
            ui_kit::body_text(ui, tr(locale, "Convert to Blueprint"));
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    draft.entity_ids.len(),
                    tr(locale, "entities selected")
                ))
                .size(13.0)
                .strong()
                .color(theme::TEXT),
            );
            let shown: Vec<&str> = draft
                .entity_names
                .iter()
                .take(4)
                .map(String::as_str)
                .collect();
            let suffix = if draft.entity_names.len() > 4 {
                "…"
            } else {
                ""
            };
            if !shown.is_empty() {
                ui.label(
                    RichText::new(format!("{}{}", shown.join(", "), suffix))
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui_kit::body_text(
                    ui,
                    tr(locale, "Convert this entity into a reusable blueprint?"),
                );
                ui.label(
                    RichText::new(draft.entity_names.first().cloned().unwrap_or_default())
                        .size(13.0)
                        .strong()
                        .color(theme::TEXT),
                );
            });
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        // Botón principal a todo el ancho del contenido. Sin botón Cancel:
        // la X/la tecla de cierre de la ventana nativa ya vuelve al inspector
        // (ver el brazo `ConvertToBlueprint` en el host).
        if ui_kit::modal_button(
            ui,
            CONVERT_BLUEPRINT_ICON,
            tr(locale, "Confirm"),
            ModalButtonStyle::Primary,
            ui.available_width(),
            true,
        ) {
            confirm = true;
        }
    });

    if confirm {
        convert_to_blueprint(app, &draft);
        // Vuelve al inspector, que ya refleja el nuevo `blueprintId`.
        app.entity_properties.convert_blueprint = None;
        if draft.from_inspector {
            app.entity_properties.open = true;
        }
    }
}

/// Crea el blueprint a partir del meta guardado de la entidad y la enlaza.
pub(crate) fn convert_to_blueprint(app: &mut EditorApp, draft: &ConvertBlueprintDraft) -> String {
    if draft.entity_ids.len() > 1 {
        return convert_group_to_blueprint(
            app,
            &draft.entity_ids,
            &draft.entity_names,
            None,
            None,
            true,
        );
    }
    let id = draft.entity_ids.first().copied().unwrap_or(0);
    let name = draft.entity_names.first().cloned().unwrap_or_default();
    convert_single_to_blueprint(app, id, &name)
}

fn convert_single_to_blueprint(app: &mut EditorApp, id: u64, entity_name: &str) -> String {
    let meta = app
        .project_state
        .entity_meta_for(id)
        .cloned()
        .unwrap_or_default();
    let selected_model = app
        .selected_entity
        .as_ref()
        .filter(|entity| entity.id == id)
        .and_then(|entity| entity.model_path.clone())
        .filter(|path| !path.trim().is_empty());
    let path = selected_model
        .or_else(|| {
            meta.get("visualModelPath")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| meta.get("path").and_then(Value::as_str))
                .map(str::to_string)
        })
        .unwrap_or_default();
    let kind = meta
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("model")
        .to_string();
    let original_category = original_entity_category(app, id, &meta);
    let (entity_category, category) = blueprint_category(&original_category);
    let meta_kind = match entity_category.as_str() {
        "character" | "player" => "character",
        "environment" => "scenario",
        _ => kind.as_str(),
    }
    .to_string();
    let selected = app
        .selected_entity
        .as_ref()
        .filter(|entity| entity.id == id);
    let physics_enabled = meta
        .get("physicsEnabled")
        .and_then(Value::as_bool)
        .or_else(|| selected.map(|entity| entity.physics_enabled));
    let physics_type = meta
        .get("physicsType")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| selected.map(|entity| entity.physics_type.clone()));
    let (scale, rotation) = entity_transform(app, id);
    let blueprint_id = next_blueprint_id(app);
    let name = format!(
        "{}_blueprint",
        entity_name.replace([' ', '/', '\\'], "_")
    );
    let mut blueprint = json!({
        "id": blueprint_id.clone(),
        "name": name,
        "sourceEntityId": id,
        "category": category,
        "entity_category": entity_category,
        "kind": kind.clone(),
        "scale": scale,
        "rotation": rotation,
        "physics_enabled": physics_enabled,
        "physics_type": physics_type,
    });
    // An imported model is stored by id alone; figures keep their marker and
    // 2D entities their image.
    let model_id = app
        .assets
        .models
        .iter()
        .filter_map(|model| Some((model, model.model_id.as_deref()?)))
        .find(|(model, model_id)| path == *model_id || path == model.path)
        .map(|(_, model_id)| model_id.to_string());
    match model_id {
        Some(model_id) => blueprint["model_id"] = json!(model_id),
        None => {
            blueprint["path"] = json!(path);
            blueprint["model"] = json!(path);
        }
    }
    if let Some(animations) = meta.get("animations") {
        blueprint["animations"] = animations.clone();
    }
    if let Some(scripts) = meta.get("scripts") {
        blueprint["scripts"] = scripts.clone();
    }
    if let Some(controls) = meta.get("controlBindings") {
        blueprint["control_bindings"] = controls.clone();
    }
    crate::editor::retarget::copy_retarget_keys(&meta, &mut blueprint);
    app.project_state.blueprints.push(blueprint);
    if app.cli.context.is_3d() {
        // Figures and merged entities store their own geometry: only the
        // engine has it, so it answers with lueprint_geometry.
        app.send_engine(json!({
            "cmd": "capture_blueprint_geometry",
            "id": id,
            "blueprint_id": blueprint_id,
        }));
    }
    // Las entidades creadas en la sesión pueden no tener meta todavía: sin
    // insertarla, el `blueprintId` se perdía y la conversión no surtía efecto.
    let entry = app
        .project_state
        .entity_meta
        .entry(id.to_string())
        .or_insert_with(|| {
            json!({
                "kind": meta_kind,
                "path": path,
                "name": entity_name,
            })
        });
    entry["blueprintId"] = json!(blueprint_id);
    entry["blueprintSource"] = json!(true);
    app.push_log(
        format!("[Blueprints] «{}» convertido en blueprint", entity_name),
        false,
    );
    blueprint_id
}

fn next_blueprint_id(app: &EditorApp) -> String {
    let base = now_millis();
    (0..)
        .map(|offset| format!("bp_{}", base + offset))
        .find(|id| {
            app.project_state
                .blueprints
                .iter()
                .all(|blueprint| blueprint.get("id").and_then(Value::as_str) != Some(id.as_str()))
        })
        .unwrap_or_else(|| format!("bp_{base}"))
}

/// Turns several selected entities into one reusable group blueprint. When
/// `capture` is given (MCP host path) parts are ready immediately; otherwise
/// the engine answers asynchronously with `blueprint_group_geometry`.
pub(crate) fn convert_group_to_blueprint(
    app: &mut EditorApp,
    entity_ids: &[u64],
    entity_names: &[String],
    explicit_name: Option<&str>,
    capture: Option<&Value>,
    capture_on_engine: bool,
) -> String {
    let mut ids = Vec::new();
    for &id in entity_ids {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return String::new();
    }
    let root_id = ids[0];
    let root_meta = app
        .project_state
        .entity_meta_for(root_id)
        .cloned()
        .unwrap_or_default();
    let original_category = original_entity_category(app, root_id, &root_meta);
    let (mut entity_category, category) = blueprint_category(&original_category);
    if entity_category.is_empty() || entity_category == "model" {
        entity_category = "object".to_string();
    }
    let blueprint_id = next_blueprint_id(app);
    let default_name = {
        let base = entity_names
            .first()
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .or_else(|| {
                root_meta
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "Group".to_string());
        format!("{}_blueprint", base.replace([' ', '/', '\\'], "_"))
    };
    let name = explicit_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or(default_name);
    let blueprint = json!({
        "id": blueprint_id,
        "name": name,
        "group": true,
        "kind": "group",
        "sourceEntityId": root_id,
        "sourceEntityIds": ids,
        "category": category,
        "entity_category": entity_category,
        "scale": [1.0, 1.0, 1.0],
        "rotation": [0.0, 0.0, 0.0, 1.0],
        "parts": [],
    });
    app.project_state.blueprints.push(blueprint);
    for (index, &id) in ids.iter().enumerate() {
        let fallback_name = entity_names.get(index).cloned();
        let entry = app
            .project_state
            .entity_meta
            .entry(id.to_string())
            .or_insert_with(|| {
                let mut meta = json!({ "kind": "model", "path": "" });
                if let Some(name) = &fallback_name {
                    meta["name"] = json!(name);
                }
                meta
            });
        if !entry.is_object() {
            *entry = json!({});
        }
        entry["blueprintId"] = json!(blueprint_id);
        entry["blueprintPart"] = json!(index);
        entry["blueprintSource"] = json!(true);
    }
    if let Some(capture) = capture {
        crate::editor::blueprint_inheritance::apply_group_capture(app, &blueprint_id, capture);
    } else if capture_on_engine {
        app.send_engine(json!({
            "cmd": "capture_blueprint_group",
            "blueprint_id": blueprint_id,
            "ids": ids,
        }));
    }
    app.push_log(
        format!(
            "[Blueprints] grupo de {} entidades convertido en blueprint",
            ids.len()
        ),
        false,
    );
    blueprint_id
}

/// Categoría original de la entidad. Primero el motor (vale también para
/// entidades creadas en la sesión, que aún no tienen meta); si no, el meta
/// guardado y por último su `kind`.
fn original_entity_category(app: &EditorApp, id: u64, meta: &Value) -> String {
    let selected = app
        .selected_entity
        .as_ref()
        .filter(|entity| entity.id == id);
    if let Some(category) = selected
        .and_then(|entity| entity.entity_category.as_deref())
        .map(str::trim)
        .filter(|category| !category.is_empty())
    {
        return category.to_string();
    }
    for key in ["entity3dCategory", "entityCategory", "category"] {
        if let Some(category) = meta
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|category| !category.is_empty())
        {
            return category.to_string();
        }
    }
    if let Some(kind) = selected
        .and_then(|entity| entity.entity_kind.as_deref())
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
    {
        return kind.to_string();
    }
    meta.get("kind")
        .and_then(Value::as_str)
        .unwrap_or("model")
        .to_string()
}

/// Agrupa la categoría para la pestaña de construcción rápida y conserva la
/// categoría real (`entity_category`) para colocarla con su física correcta.
pub(crate) fn blueprint_category(original: &str) -> (String, &'static str) {
    let normalized = original.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "character" => ("character".to_string(), "character"),
        "player" => ("player".to_string(), "character"),
        "environment" | "scenario" | "ground" => ("environment".to_string(), "environment"),
        "weapon" => ("weapon".to_string(), "weapon"),
        "projectile" => ("projectile".to_string(), "projectile"),
        "animal" => ("animal".to_string(), "animal"),
        "creature" => ("creature".to_string(), "creature"),
        "" => ("object".to_string(), "object"),
        _ => (normalized, "object"),
    }
}

/// Transformación actual de la entidad: usa los campos vivos del inspector
/// (el usuario pudo cambiar el tamaño sin que el snapshot del motor se
/// actualice todavía) y cae al snapshot del motor si no está abierto.
fn entity_transform(app: &EditorApp, id: u64) -> ([f32; 3], [f32; 4]) {
    let state = &app.entity_properties;
    if let Some(entity) = state.entity.as_ref().filter(|entity| entity.id == id) {
        let scale: [f32; 3] = std::array::from_fn(|axis| {
            state.scl_draft[axis]
                .trim()
                .parse::<f32>()
                .ok()
                .unwrap_or(entity.scale[axis])
        });
        let rotation = if state.is_3d {
            let degrees: [f32; 3] = std::array::from_fn(|axis| {
                state.rot_draft[axis]
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .unwrap_or(state.rot_focus_deg[axis])
            });
            let quat = glam::Quat::from_euler(
                glam::EulerRot::YXZ,
                degrees[1].to_radians(),
                degrees[0].to_radians(),
                degrees[2].to_radians(),
            );
            [quat.x, quat.y, quat.z, quat.w]
        } else {
            entity.rotation
        };
        return (scale, rotation);
    }
    if let Some(entity) = app
        .selected_entity
        .as_ref()
        .filter(|entity| entity.id == id)
    {
        return (entity.scale, entity.rotation);
    }
    ([1.0; 3], [0.0, 0.0, 0.0, 1.0])
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::app::EditorApp;
    use crate::editor::cli::Cli;

    #[test]
    fn convert_blueprint_icon_is_the_blueprint_glyph_not_the_generic_square() {
        // Compartido por el inspector y esta confirmación.
        assert_eq!(CONVERT_BLUEPRINT_ICON, icons::BLUEPRINT);
        assert_ne!(CONVERT_BLUEPRINT_ICON, icons::SQUARE);
    }

    #[test]
    fn conversion_creates_blueprint_and_links_entity_without_saved_meta() {
        let mut app = EditorApp::new(Cli::default());
        app.entity_properties.is_character = true;
        let draft = ConvertBlueprintDraft {
            entity_ids: vec![42],
            entity_names: vec!["Hero Test".to_string()],
            from_inspector: true,
        };

        convert_to_blueprint(&mut app, &draft);

        assert_eq!(app.project_state.blueprints.len(), 1);
        let blueprint = &app.project_state.blueprints[0];
        assert_eq!(blueprint["name"], json!("Hero_Test_blueprint"));
        assert_eq!(blueprint["category"], json!("object"));
        let meta = app
            .project_state
            .entity_meta_for(42)
            .expect("la entidad convertida debe quedar enlazada");
        assert_eq!(meta["blueprintId"], blueprint["id"]);
    }

    #[test]
    fn conversion_uses_the_engine_category_of_new_entities() {
        let mut app = EditorApp::new(Cli::default());
        app.selected_entity = Some(crate::editor::app::SelectedEntity {
            box_shape: None,
            npc_ai: None,
            is_npc: false,
            ground_blend: None,
            id: 7,
            name: "Hero".to_string(),
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            physics_enabled: true,
            physics_type: "dynamic".to_string(),
            entity_category: Some("character".to_string()),
            entity_kind: Some("model".to_string()),
            model_path: None,
            blueprint_id: None,
            tooltip_id: None,
            interactable_enabled: false,
        });
        let draft = ConvertBlueprintDraft {
            entity_ids: vec![7],
            entity_names: vec!["Hero".to_string()],
            from_inspector: true,
        };

        convert_to_blueprint(&mut app, &draft);

        let blueprint = &app.project_state.blueprints[0];
        assert_eq!(blueprint["category"], json!("character"));
        assert_eq!(blueprint["entity_category"], json!("character"));
    }

    #[test]
    fn conversion_uses_the_engine_model_path_of_new_entities() {
        let mut app = EditorApp::new(Cli::default());
        app.selected_entity = Some(crate::editor::app::SelectedEntity {
            box_shape: None,
            npc_ai: None,
            is_npc: false,
            ground_blend: None,
            id: 9,
            name: "Environment_01".to_string(),
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            physics_enabled: true,
            physics_type: "static".to_string(),
            entity_category: Some("environment".to_string()),
            entity_kind: Some("model".to_string()),
            model_path: Some("model_tree_dry".to_string()),
            blueprint_id: None,
            tooltip_id: None,
            interactable_enabled: false,
        });
        let draft = ConvertBlueprintDraft {
            entity_ids: vec![9],
            entity_names: vec!["Environment_01".to_string()],
            from_inspector: true,
        };

        convert_to_blueprint(&mut app, &draft);

        let blueprint = &app.project_state.blueprints[0];
        assert_eq!(blueprint["model"], json!("model_tree_dry"));
        assert_eq!(blueprint["path"], json!("model_tree_dry"));
        assert_eq!(blueprint["category"], json!("environment"));
        let meta = app
            .project_state
            .entity_meta_for(9)
            .expect("la entidad convertida debe quedar enlazada");
        assert_eq!(meta["kind"], json!("scenario"));
        assert_eq!(meta["path"], json!("model_tree_dry"));
    }

    #[test]
    fn conversion_uses_the_live_inspector_scale() {
        let mut app = EditorApp::new(Cli::default());
        app.entity_properties.is_3d = true;
        app.entity_properties.entity = Some(crate::editor::entity_properties::PropEntity {
            id: 5,
            name: "Tree".to_string(),
            scale: [1.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            ..Default::default()
        });
        app.entity_properties.scl_draft = [
            "2.000".to_string(),
            "3.000".to_string(),
            "4.000".to_string(),
        ];
        app.entity_properties.rot_draft = [
            "0.0".to_string(),
            "90.0".to_string(),
            "0.0".to_string(),
            "1.00".to_string(),
        ];
        let draft = ConvertBlueprintDraft {
            entity_ids: vec![5],
            entity_names: vec!["Tree".to_string()],
            from_inspector: true,
        };

        convert_to_blueprint(&mut app, &draft);

        let blueprint = &app.project_state.blueprints[0];
        assert_eq!(blueprint["scale"], json!([2.0, 3.0, 4.0]));
        let rotation = blueprint["rotation"].as_array().expect("rotación");
        let y = rotation[1].as_f64().expect("y");
        assert!((y - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-4);
    }

    #[test]
    fn conversion_preserves_retarget_keys_in_blueprint() {
        let mut app = EditorApp::new(Cli::default());
        app.project_state.entity_meta.insert(
            "42".to_string(),
            json!({
                "kind": "character",
                "path": "model_hero",
                "retarget_clips": [
                    { "clip": "wave", "source_model_id": "model_source" }
                ]
            }),
        );
        let draft = ConvertBlueprintDraft {
            entity_ids: vec![42],
            entity_names: vec!["Hero".to_string()],
            from_inspector: true,
        };

        convert_to_blueprint(&mut app, &draft);

        let blueprint = &app.project_state.blueprints[0];
        assert_eq!(blueprint["retarget_clips"][0]["clip"], json!("wave"));
    }

    #[test]
    fn conversion_groups_every_category_and_keeps_the_original() {
        assert_eq!(
            blueprint_category("scenario"),
            ("environment".to_string(), "environment")
        );
        assert_eq!(
            blueprint_category("player"),
            ("player".to_string(), "character")
        );
        for category in ["weapon", "projectile", "animal", "creature"] {
            assert_eq!(
                blueprint_category(category),
                (category.to_string(), category),
                "la categoría {category} debe tener su propia pestaña"
            );
        }
        assert_eq!(
            blueprint_category("unknown"),
            ("unknown".to_string(), "object")
        );
    }
}
