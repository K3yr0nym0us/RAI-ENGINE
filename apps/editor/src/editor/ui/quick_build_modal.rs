//! Contenido de la ventana nativa de construcción rápida (blueprints).
//!
//! La lista sale del `ProjectState` que el editor mantiene como fuente de verdad.
//! Al elegir, el propio editor construye y envía el comando de ghost/colocación
//! al motor; al borrar, elimina entidades y blueprints de su estado.

use egui::RichText;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::blueprint_inheritance::value_id;
use crate::editor::ui::sidebar_left::QuickBuildDeleteDraft;

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetEntry;
use crate::editor::i18n::{t_ctx, tr};
use crate::editor::model_thumbnails::ModelThumbnailCache;
use crate::editor::theme;

use super::widgets;

#[derive(Clone)]
struct BlueprintItem {
    id: String,
    name: String,
    category: &'static str,
    is_3d: bool,
    /// Modelo de la biblioteca que representa el blueprint, si se pudo resolver.
    model_id: Option<String>,
    raw: Value,
}

/// The card list is rebuilt every frame: leave the baked mesh behind.
fn card_data(blueprint: &Value) -> Value {
    let Some(object) = blueprint.as_object() else {
        return blueprint.clone();
    };
    object
        .iter()
        .filter(|(key, _)| key.as_str() != "merged_mesh")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// Modelo de la biblioteca al que apunta un blueprint (por `model_id` o ruta).
fn blueprint_model<'a>(models: &'a [AssetEntry], blueprint: &Value) -> Option<&'a AssetEntry> {
    let reference = ["model", "model_id", "visualModelPath", "path"]
        .iter()
        .filter_map(|key| blueprint.get(*key).and_then(Value::as_str))
        .find(|value| !value.is_empty())?;
    models
        .iter()
        .find(|model| model.path == reference || model.model_id.as_deref() == Some(reference))
}

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .map(|id| id.to_string())
        })
        .unwrap_or_default()
}

fn category_of(value: &Value) -> &'static str {
    let category = value
        .get("entity_category")
        .or_else(|| value.get("category"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match category.as_str() {
        "character" | "player" => "character",
        "environment" | "scenario" | "ground" => "environment",
        "weapon" => "weapon",
        "projectile" => "projectile",
        "animal" => "animal",
        "creature" => "creature",
        _ => match value.get("kind").and_then(Value::as_str).unwrap_or("") {
            "character" | "player" => "character",
            "scenario" | "environment" => "environment",
            _ => "object",
        },
    }
}

/// Tarjeta de 80×80 con icono/preview y nombre, como el `BluePrintCard` de React.
fn blueprint_card(
    ui: &mut egui::Ui,
    blueprint: &BlueprintItem,
    thumbnails: &mut ModelThumbnailCache,
    on_delete: &mut dyn FnMut(),
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(80.0, 80.0), egui::Sense::click());
    let fill = if response.hovered() {
        egui::Color32::from_white_alpha(12)
    } else {
        egui::Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(8),
        fill,
        egui::Stroke::new(1.0, theme::OUTLINE_SECONDARY),
        egui::StrokeKind::Inside,
    );
    // Miniatura renderizada por el motor cuando está lista; mientras tanto, el
    // icono de rejilla (2D) o de caja (3D), igual que el fallback de React.
    let preview_side = 44.0;
    let preview_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.min.y + 6.0 + preview_side * 0.5),
        egui::vec2(preview_side, preview_side),
    );
    let texture = blueprint
        .model_id
        .as_deref()
        .and_then(|model_id| thumbnails.texture(ui.ctx(), model_id));
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            preview_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else {
        let icon = if blueprint.is_3d {
            icons::CUBE
        } else {
            icons::GRID_NINE
        };
        painter.text(
            egui::pos2(rect.center().x, rect.min.y + 28.0),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(24.0),
            theme::TEXT,
        );
    }
    let name = if blueprint.name.chars().count() > 12 {
        format!("{}…", blueprint.name.chars().take(11).collect::<String>())
    } else {
        blueprint.name.clone()
    };
    painter.text(
        egui::pos2(rect.center().x, rect.max.y - 9.0),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(10.0),
        theme::TEXT,
    );
    // Botón rojo de borrado en la esquina, como en la tarjeta de React.
    let delete_rect = egui::Rect::from_center_size(
        rect.right_top() - egui::vec2(11.0, -11.0),
        egui::vec2(20.0, 20.0),
    );
    painter.circle_filled(delete_rect.center(), 10.0, theme::DANGER);
    painter.text(
        delete_rect.center(),
        egui::Align2::CENTER_CENTER,
        icons::TRASH,
        egui::FontId::proportional(10.0),
        egui::Color32::WHITE,
    );
    let clicked = response.clicked();
    let pointer = response.interact_pointer_pos();
    if clicked && pointer.is_some_and(|pos| delete_rect.contains(pos)) {
        on_delete();
        false
    } else {
        clicked
    }
}

fn array3(value: Option<&Value>, default: [f32; 3]) -> [f32; 3] {
    value
        .and_then(Value::as_array)
        .and_then(|values| {
            let floats: Vec<f32> = values
                .iter()
                .filter_map(Value::as_f64)
                .map(|v| v as f32)
                .collect();
            <[f32; 3]>::try_from(floats).ok()
        })
        .unwrap_or(default)
}

fn array4(value: Option<&Value>, default: [f32; 4]) -> [f32; 4] {
    value
        .and_then(Value::as_array)
        .and_then(|values| {
            let floats: Vec<f32> = values
                .iter()
                .filter_map(Value::as_f64)
                .map(|v| v as f32)
                .collect();
            <[f32; 4]>::try_from(floats).ok()
        })
        .unwrap_or(default)
}

/// Comando de colocación que antes construía React (QuickBuildBridge). El motor
/// completa el resto del metadata desde su registro por `preview_blueprint_id`.
fn placement_command(app: &EditorApp, blueprint: &Value) -> Value {
    let id = value_id(blueprint.get("id")).unwrap_or_default();
    let name = text_field(blueprint, "name");
    let model = text_field(blueprint, "model");
    let path = if model.is_empty() {
        text_field(blueprint, "path")
    } else {
        model.clone()
    };
    let first_frame = blueprint
        .get("animations")
        .and_then(Value::as_array)
        .and_then(|animations| animations.first())
        .and_then(|animation| animation.get("frames"))
        .and_then(Value::as_array)
        .and_then(|frames| frames.first())
        .and_then(|frame| frame.get("path"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let is_3d = app.cli.context.is_3d();
    let preview_path = if is_3d {
        if path.is_empty() {
            first_frame.to_string()
        } else {
            app.assets
                .models
                .iter()
                .find(|asset| {
                    asset.path == path || asset.model_id.as_deref() == Some(path.as_str())
                })
                .map(|asset| asset.path.clone())
                .unwrap_or(path)
        }
    } else if first_frame.is_empty() {
        path.clone()
    } else {
        first_frame.to_string()
    };
    let kind = text_field(blueprint, "kind");
    let category = text_field(blueprint, "entity_category");
    let category = if category.is_empty() {
        text_field(blueprint, "category")
    } else {
        category
    };
    let category = if category.is_empty() {
        "character".to_string()
    } else {
        category
    };
    let scale = array3(blueprint.get("scale"), [1.0, 1.0, 1.0]);
    let rotation = array4(blueprint.get("rotation"), [0.0, 0.0, 0.0, 1.0]);
    let blueprint_id = value_id(blueprint.get("id"));
    let mut preview_blueprint = json!({
        "category": category,
        "model": model,
        "colision": blueprint.get("colision").or_else(|| blueprint.get("physics_enabled")).cloned().unwrap_or(json!(category == "environment")),
        "physics_type": blueprint.get("physics_type").cloned().unwrap_or(Value::Null),
        "physics_enabled": blueprint.get("physics_enabled").cloned().unwrap_or(Value::Null),
        "rotation": rotation,
        "scale": scale,
        "blueprint_id": blueprint_id,
        "template_name": text_field(blueprint, "name"),
    });
    // Los scripts del blueprint se cargan en la instancia nueva; las
    // animaciones 3D vienen incrustadas en el modelo.
    if let Some(scripts) = blueprint
        .get("scripts")
        .and_then(Value::as_array)
        .filter(|scripts| !scripts.is_empty())
    {
        preview_blueprint["scripts"] = json!(scripts);
    }
    if let Some(animations) = blueprint.get("animations").and_then(Value::as_array) {
        if let Some(default) = animations
            .iter()
            .find(|animation| animation.get("is_default") == Some(&Value::Bool(true)))
            .and_then(|animation| animation.get("name"))
            .and_then(Value::as_str)
        {
            preview_blueprint["default_animation"] = json!(default);
        }
        let root_motion: Vec<&Value> = animations
            .iter()
            .filter(|animation| animation.get("root_motion") == Some(&Value::Bool(true)))
            .filter_map(|animation| animation.get("name"))
            .collect();
        if !root_motion.is_empty() {
            preview_blueprint["root_motion_animations"] = json!(root_motion);
        }
    }
    // Figures and merged entities carry their own geometry.
    for key in ["box_shape", "merged_mesh", "colision"] {
        if let Some(value) = blueprint.get(key) {
            preview_blueprint[key] = value.clone();
        }
    }
    // Preserve retarget transfers of the template; the engine applies them
    // to the newly placed entity when it builds the instance.
    crate::editor::retarget::copy_retarget_keys(blueprint, &mut preview_blueprint);
    let mut command = json!({
        "cmd": "set_active_tool",
        "tool": "quick_build_place",
        "preview_path": preview_path,
        "preview_kind": if is_3d { "model" } else if kind == "scenario" { "scenario" } else { "character" },
        "preview_scale": scale,
        "preview_name": name,
        "preview_blueprint_id": id,
        "preview_blueprint": preview_blueprint,
    });
    if is_3d {
        command["preview_entity_category"] = json!(category);
        command["preview_rotation"] = json!(rotation);
    }
    command
}

/// Dibuja el selector en la ventana modal externa.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let mut tab = app.left_sidebar.quick_build_tab;
    let blueprints: Vec<BlueprintItem> = app
        .project_state
        .blueprints
        .iter()
        .map(|value| BlueprintItem {
            id: text_field(value, "id"),
            name: {
                let name = text_field(value, "name");
                if name.is_empty() {
                    text_field(value, "id")
                } else {
                    name
                }
            },
            category: category_of(value),
            is_3d: value.get("box_shape").is_some()
                || value.get("merged_mesh").is_some()
                || ["model", "model_id", "visualModelPath"]
                    .iter()
                    .filter_map(|key| value.get(*key).and_then(serde_json::Value::as_str))
                    .any(|path| {
                        let path = path.to_ascii_lowercase();
                        path.ends_with(".glb")
                        || path.ends_with(".gltf")
                        || path.ends_with(".fbx")
                        // Modelos importados (`model_*`) y variantes (`archivo#v...`)
                        // no terminan en extensión pero siguen siendo mallas 3D.
                        || path.starts_with("model_")
                        || path.contains("#v")
                    }),
            model_id: blueprint_model(&app.assets.models, value)
                .and_then(|model| model.model_id.clone()),
            raw: card_data(value),
        })
        .collect();
    // Las tarjetas comparten la caché de miniaturas con la biblioteca de modelos.
    let preview_models: Vec<AssetEntry> = blueprints
        .iter()
        .filter_map(|blueprint| blueprint_model(&app.assets.models, &blueprint.raw).cloned())
        .collect();
    for command in app
        .model_thumbnails
        .pump(&app.assets.models, preview_models.iter())
    {
        app.send_engine(command);
    }
    let mut selected: Option<BlueprintItem> = None;
    let mut delete_clicked: Option<BlueprintItem> = None;
    tab = tab.min(6);

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ui, |ui| {
            let tabs = [
                tr(locale, "Characters"),
                t_ctx(locale, "Environment", "world"),
                tr(locale, "Objects"),
                tr(locale, "Weapons"),
                tr(locale, "Animals"),
                tr(locale, "Creatures"),
                tr(locale, "Projectiles"),
            ];
            let tab_width =
                ((ui.available_width() - ui.spacing().item_spacing.x * 6.0) / 7.0).max(60.0);
            ui.horizontal(|ui| {
                for (index, label) in tabs.iter().enumerate() {
                    if widgets::modal_tab_sized(ui, label, tab == index, tab_width) {
                        tab = index;
                    }
                }
            });
            ui.add_space(10.0);

            let keys = [
                "character",
                "environment",
                "object",
                "weapon",
                "projectile",
                "animal",
                "creature",
            ];
            let filtered: Vec<&BlueprintItem> = blueprints
                .iter()
                .filter(|blueprint| blueprint.category == keys[tab])
                .collect();
            if filtered.is_empty() {
                ui.label(
                    RichText::new(tr(locale, "No blueprints in this category"))
                        .size(13.0)
                        .italics()
                        .color(theme::TEXT_MUTED),
                );
                return;
            }

            ui.label(
                RichText::new(tr(
                    locale,
                    "Select a blueprint to activate quick build mode.",
                ))
                .size(13.0)
                .color(theme::TEXT_MUTED),
            );
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("quick_build_cards")
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for blueprint in filtered {
                            if blueprint_card(ui, blueprint, &mut app.model_thumbnails, &mut || {
                                delete_clicked = Some(blueprint.clone());
                            }) {
                                selected = Some(blueprint.clone());
                            }
                        }
                    });
                });
        });

    // Al pulsar la papelera se prepara el dialogo anidado de confirmacion.
    if let Some(blueprint) = delete_clicked {
        let count = app
            .project_state
            .entity_meta
            .values()
            .filter(|meta| value_id(meta.get("blueprintId")) == Some(blueprint.id.clone()))
            .count();
        app.left_sidebar.quick_build_delete = Some(QuickBuildDeleteDraft {
            blueprint: blueprint.raw,
            linked_count: count,
        });
    }

    // Dialogo anidado: mismo flujo que el InlineNestedDialog del renderer.
    let draft = app.left_sidebar.quick_build_delete.take();
    if let Some(draft) = draft {
        let name = text_field(&draft.blueprint, "name");
        let count = draft.linked_count;
        let mut mode: Option<&'static str> = None;
        let mut dismiss = false;
        let modal = egui::Modal::new(egui::Id::new("quick_build_delete_dialog"))
            .frame(
                egui::Frame::popup(&ui.ctx().style_of(egui::Theme::Dark))
                    .fill(theme::PANEL_BG)
                    .stroke(egui::Stroke::new(1.0, theme::BORDER))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui.ctx(), |ui| {
                ui.label(
                    RichText::new(tr(locale, "Delete blueprint"))
                        .size(15.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(locale, "This action will delete the blueprint"))
                        .size(13.0)
                        .color(theme::TEXT),
                    );
                    ui.label(RichText::new(&name).size(13.0).strong().color(theme::TEXT));
                });
                ui.add_space(8.0);
                if count > 0 {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tr(locale, "There are"))
                                .size(13.0)
                                .color(theme::TEXT),
                        );
                        ui.label(RichText::new(count.to_string()).size(13.0).strong().color(theme::TEXT));
                        ui.label(
                            RichText::new(tr(locale, "entities based on this blueprint. What do you want to do with them?"))
                            .size(13.0)
                            .color(theme::TEXT),
                        );
                    });
                    ui.add_space(12.0);
                    let delete_all_label = format!(
                        "{} ({})",
                        tr(locale, "Delete all entities"),
                        count
                    );
                    if widgets::modal_button(
                        ui,
                        icons::TRASH,
                        &delete_all_label,
                        widgets::ModalButtonStyle::Danger,
                        220.0,
                        true,
                    ) {
                        mode = Some("with_entities");
                    }
                    ui.add_space(6.0);
                    if widgets::modal_button(
                        ui,
                        icons::ARROW_RIGHT,
                        tr(locale, "Convert to standalone entities"),
                        widgets::ModalButtonStyle::Primary,
                        220.0,
                        true,
                    ) {
                        mode = Some("keep_entities");
                    }
                } else {
                    ui.label(
                        RichText::new(tr(locale, "Cannot be undone."))
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(12.0);
                    if widgets::modal_button(
                        ui,
                        icons::TRASH,
                        tr(locale, "Delete"),
                        widgets::ModalButtonStyle::Danger,
                        110.0,
                        true,
                    ) {
                        mode = Some("with_entities");
                    }
                }
                ui.add_space(10.0);
                if widgets::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Cancel"),
                    widgets::ModalButtonStyle::Secondary,
                    100.0,
                    true,
                ) {
                    dismiss = true;
                }
            });
        if modal.should_close() {
            dismiss = true;
        }
        if let Some(mode) = mode {
            // Borrado 100% nativo: entidades y catálogo los gestiona el editor.
            let bp = &draft.blueprint;
            let bp_id = value_id(bp.get("id")).unwrap_or_default();
            if mode == "with_entities" {
                let ids: Vec<u64> = app
                    .project_state
                    .entity_meta
                    .iter()
                    .filter(|(_, meta)| value_id(meta.get("blueprintId")) == Some(bp_id.clone()))
                    .filter_map(|(id, _)| id.parse::<u64>().ok())
                    .collect();
                for id in ids {
                    app.send_engine(json!({ "cmd": "remove_entity", "id": id }));
                }
            } else {
                for meta in app.project_state.entity_meta.values_mut() {
                    if value_id(meta.get("blueprintId")) != Some(bp_id.clone()) {
                        continue;
                    }
                    for (source, target) in [
                        ("physics_enabled", "physicsEnabled"),
                        ("physics_type", "physicsType"),
                        ("animations", "animations"),
                        ("scripts", "scripts"),
                        ("control_bindings", "controlBindings"),
                    ] {
                        if let Some(value) = bp.get(source) {
                            meta[target] = value.clone();
                        }
                    }
                    crate::editor::retarget::copy_retarget_keys(bp, meta);
                    if let Some(object) = meta.as_object_mut() {
                        object.remove("blueprintId");
                        object.remove("blueprintOverrides");
                        object.remove("blueprintSource");
                    }
                }
            }
            app.project_state
                .blueprints
                .retain(|entry| value_id(entry.get("id")) != Some(bp_id.clone()));
            if app.quick_build_active.as_deref() == Some(bp_id.as_str()) {
                app.quick_build_active = None;
            }
        } else if !dismiss {
            app.left_sidebar.quick_build_delete = Some(draft);
        }
    }

    if let Some(blueprint) = selected {
        let name = blueprint.name.clone();
        app.quick_build_active = Some(name.clone());
        let full = app
            .project_state
            .blueprints
            .iter()
            .find(|entry| value_id(entry.get("id")) == value_id(blueprint.raw.get("id")))
            .unwrap_or(&blueprint.raw);
        app.send_engine(placement_command(app, full));
        app.placement_hint = Some(
            tr(
                locale,
                "Move the cursor over the world and click to place the entity",
            )
            .to_string(),
        );
        app.left_sidebar.quick_build_open = false;
    }
    app.left_sidebar.quick_build_tab = tab;
}

#[cfg(test)]
mod tests {
    use super::{category_of, placement_command};
    use crate::editor::app::EditorApp;
    use crate::editor::cli::Cli;
    use serde_json::json;

    #[test]
    fn each_blueprint_category_keeps_its_own_tab() {
        for category in [
            "character",
            "environment",
            "object",
            "weapon",
            "projectile",
            "animal",
            "creature",
        ] {
            assert_eq!(
                category_of(&json!({ "category": category })),
                category,
                "la categoría {category} debe tener su propia pestaña"
            );
        }
        assert_eq!(category_of(&json!({ "category": "player" })), "character");
        assert_eq!(category_of(&json!({ "kind": "scenario" })), "environment");
    }

    #[test]
    fn entity_category_wins_over_the_quick_build_group() {
        assert_eq!(
            category_of(&json!({ "entity_category": "weapon", "category": "object" })),
            "weapon"
        );
    }

    #[test]
    fn placement_command_inherits_scale_scripts_and_animations() {
        let app = EditorApp::new(Cli::default());
        let blueprint = json!({
            "id": "bp_tree",
            "name": "Tree",
            "model": "model_tree",
            "category": "environment",
            "entity_category": "environment",
            "scale": [2.0, 3.0, 4.0],
            "scripts": [{ "name": "tree.rhai", "source": "print(1);" }],
            "animations": [
                { "name": "Idle", "is_default": true, "root_motion": false },
                { "name": "Walk", "is_default": false, "root_motion": true }
            ],
            "retarget_source_model_id": "model_source",
            "retarget_clip": "Wave",
            "retarget_clips": [
                { "clip": "Wave", "source_model_id": "model_source" }
            ],
        });

        let command = placement_command(&app, &blueprint);

        assert_eq!(command["preview_scale"], json!([2.0, 3.0, 4.0]));
        assert_eq!(
            command["preview_blueprint"]["scale"],
            json!([2.0, 3.0, 4.0])
        );
        assert_eq!(
            command["preview_blueprint"]["scripts"],
            json!([{ "name": "tree.rhai", "source": "print(1);" }])
        );
        assert_eq!(
            command["preview_blueprint"]["default_animation"],
            json!("Idle")
        );
        assert_eq!(
            command["preview_blueprint"]["root_motion_animations"],
            json!(["Walk"])
        );
        assert_eq!(
            command["preview_blueprint"]["retarget_source_model_id"],
            json!("model_source")
        );
        assert_eq!(
            command["preview_blueprint"]["retarget_clips"][0]["clip"],
            json!("Wave")
        );
    }
}
