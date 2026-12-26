use egui::{RichText, Vec2};
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::assets::{AssetEntry, AssetLists};
use crate::editor::cli::Locale;
use crate::editor::entity_properties::{
    ConvertBlueprintDraft, EntityPropertiesState, ModelChoice, ModelPicker,
};
use crate::editor::theme;
use rai_engine_3d::ipc::normalize_model_library_category;

use super::super::convert_blueprint_modal::CONVERT_BLUEPRINT_ICON;
use super::super::widgets;
use super::common::*;

/// Selector «Reemplazar modelo» a partir de la biblioteca viva del motor.
/// Muestra solo los modelos de la categoría de la entidad (la misma
/// normalización que el acordeón «Crear entidad») y deja el modelo actual en la
/// lista, preseleccionado, para que se vea qué tiene asignado.
pub(super) fn model_picker_for(
    models: &[AssetEntry],
    active_scene_id: u64,
    intent: &str,
    current: &str,
) -> crate::editor::entity_properties::ModelPicker {
    let key = |v: &str| {
        v.replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase()
    };
    let base = |v: &str| key(v.rsplit(['/', '\\']).next().unwrap_or(v));
    let current_key = key(current);
    let current_base = base(current);
    let in_category = |m: &&crate::editor::assets::AssetEntry| {
        m.is_visible_in_scene(active_scene_id)
            && normalize_model_library_category(m.category.as_deref())
                .unwrap_or_else(|| "object".to_string())
                == match intent {
                    "character" => "character",
                    "environment" => "environment",
                    "weapon" => "weapon",
                    "projectile" => "projectile",
                    "animal" => "animal",
                    "creature" => "creature",
                    _ => "object",
                }
    };
    // El meta puede guardar la ruta de origen, el `model_id` o un marcador:
    // compara por path, por nombre de archivo, por label y por `model_id`.
    let is_current = |m: &&crate::editor::assets::AssetEntry| {
        let label = if m.name.trim().is_empty() {
            base(&m.path)
        } else {
            m.name.clone()
        };
        key(&m.path) == current_key
            || base(&m.path) == current_base
            || key(&label) == current_base
            || m.model_id
                .as_deref()
                .is_some_and(|id| key(id) == current_key)
    };

    // Nombre del modelo asignado, para mostrarlo encima del select.
    let current_label = models
        .iter()
        .find(|m| is_current(m))
        .map(|m| {
            if m.name.trim().is_empty() {
                base(&m.path)
            } else {
                m.name.clone()
            }
        })
        .unwrap_or_else(|| {
            if current.is_empty() {
                "-".to_string()
            } else {
                base(current)
            }
        });

    let mut choices: Vec<crate::editor::entity_properties::ModelChoice> = models
        .iter()
        .filter(|m| in_category(m))
        // El modelo ya asignado no es una opción válida de reemplazo.
        .filter(|m| !is_current(m))
        .map(|m| crate::editor::entity_properties::ModelChoice {
            label: if m.name.trim().is_empty() {
                base(&m.path)
            } else {
                m.name.clone()
            },
            path: m.path.clone(),
            state: m.state.clone().unwrap_or_else(|| "ready".to_string()),
        })
        .collect();
    choices.sort_by_key(|choice| choice.label.to_ascii_lowercase());

    crate::editor::entity_properties::ModelPicker {
        choices,
        // El select arranca vacío: el usuario elige explícitamente el nuevo modelo.
        selected: None,
        active_scene_id,
        intent: intent.to_string(),
        current: current.to_string(),
        current_label,
    }
}

/// `true` si la opción se puede elegir: mismo criterio que el motor, que deja
/// `baking_tiers` como usable (el modelo ya se dibuja).
pub(super) fn choice_is_selectable(choice: &ModelChoice) -> bool {
    AssetLists::model_is_selectable(Some(choice.state.as_str()))
}

/// Conserva el modelo elegido en el frame anterior. La lista se reconstruye cada
/// frame desde la biblioteca viva del motor, así que sin esto la selección se
/// perdería; solo se descarta si el modelo desapareció o si el motor aún no lo
/// permite (`importing`/`failed`).
pub(super) fn carry_selection(picker: &mut ModelPicker, previous: Option<&str>) {
    let still_selectable = previous.is_some_and(|path| {
        picker
            .choices
            .iter()
            .any(|choice| choice.path == path && choice_is_selectable(choice))
    });
    picker.selected = if still_selectable {
        previous.map(str::to_string)
    } else {
        None
    };
}

pub(super) fn model_actions(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    models: &[AssetEntry],
    active_scene_id: u64,
    locale: Locale,
) {
    if state.is_collider || state.is_execution_area {
        return;
    }
    let is_3d = state.is_3d;
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    // Un emisor de partículas no usa modelo: solo se muestra «Convertir a
    // Blueprint» y ocupa todo el ancho. En entidades normales, 50% cada uno.
    let show_replace = is_3d && !state.is_from_blueprint && state.particle_draft.is_none();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        let half = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
        let action_width = if show_replace {
            half
        } else {
            ui.available_width()
        };
        if show_replace {
            let label = t(locale, "Replace model");
            if outline_button(ui, icons::CUBE, &label, theme::INFO, true, Some(half)) {
                // Cada entidad solo ofrece modelos de su propia categoría.
                let intent = if state.is_player || state.is_character {
                    "character"
                } else if state.is_projectile {
                    "projectile"
                } else if state.is_environment {
                    "environment"
                } else {
                    state.entity_category.as_deref().unwrap_or("object")
                };
                let current = state.current_model_path.clone().unwrap_or_default();
                state.model_picker =
                    Some(model_picker_for(models, active_scene_id, intent, &current));
                // El inspector se cierra mientras el selector está abierto. Si se
                // cancela (X de la ventana) se reabrirá; si se confirma, no.
                state.open = false;
                state.reopen_after_model_picker = true;
            }
        }
        if state.is_from_blueprint {
            let tooltip = match state.linked_blueprint_name.as_deref() {
                Some(name) => format!("{}: {}", t(locale, "Based on blueprint"), name),
                None => t(locale, "Based on blueprint"),
            };
            let label = t(locale, "Based on blueprint");
            let _ = outline_button(
                ui,
                icons::SQUARE,
                &label,
                theme::OUTLINE_SECONDARY,
                false,
                Some(action_width),
            );
            ui.label(RichText::new("").size(1.0)).on_hover_text(tooltip);
        } else if state.is_merged {
            let label = t(locale, "Convert to Blueprint");
            ui.scope(|ui| {
                outline_button(
                    ui,
                    CONVERT_BLUEPRINT_ICON,
                    &label,
                    theme::OUTLINE_SECONDARY,
                    false,
                    Some(action_width),
                );
            })
            .response
            .on_hover_text(t(
                locale,
                "Merged entities cannot become blueprints yet: their geometry would be lost.",
            ));
        } else {
            let label = t(locale, "Convert to Blueprint");
            if outline_button(
                ui,
                CONVERT_BLUEPRINT_ICON,
                &label,
                theme::ACCENT,
                true,
                Some(action_width),
            ) {
                // La confirmación es una ventana nativa aparte
                // (`NativeModal::ConvertToBlueprint`), como el resto de modales.
                // El inspector se cierra mientras está abierta y se reabre al
                // confirmar o cancelar.
                state.convert_blueprint = Some(ConvertBlueprintDraft {
                    entity_id: id,
                    entity_name: state
                        .entity
                        .as_ref()
                        .map(|e| e.name.clone())
                        .unwrap_or_default(),
                });
                state.open = false;
            }
        }
    });
}

/// Selector de modelos en su propia ventana nativa.
/// Se dibuja igual que el resto de modales del sistema: `CentralPanel` con el
/// frame y el espaciado de tema, sin un `egui::Window` anidado en el inspector.
pub(crate) fn model_picker_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(previous) = app.entity_properties.model_picker.take() else {
        return;
    };
    let mut close = false;
    let mut commands: Vec<Value> = Vec::new();

    // Reconstruye la lista cada frame desde la biblioteca viva del motor. Un
    // modelo en `baking_tiers` ya es usable (el tier activo está en disco), así
    // que se puede elegir igual que uno `ready`; solo los que aún se importan o
    // fallaron quedan fuera.
    let models = app.assets.models.clone();
    let mut picker = model_picker_for(
        &models,
        previous.active_scene_id,
        &previous.intent,
        &previous.current,
    );
    carry_selection(&mut picker, previous.selected.as_deref());

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            section_label(ui, &t(locale, "Current model:"));
            ui.label(body(&picker.current_label, 12.0));
            ui.add_space(8.0);
            section_label(ui, &t(locale, "New model"));

            let selected_label = picker
                .selected
                .as_deref()
                .and_then(|path| picker.choices.iter().find(|c| c.path == path))
                .map(|choice| choice.label.clone())
                .unwrap_or_else(|| "-".to_string());
            let mut changed: Option<String> = None;
            egui::ComboBox::from_id_salt("replace_model_picker")
                .width(ui.available_width())
                .selected_text(&selected_label)
                .show_ui(ui, |ui| {
                    for choice in &picker.choices {
                        // Solo `importing`/`failed` bloquean la opción: un modelo
                        // en `baking_tiers` es usable y se puede elegir.
                        let selectable = choice_is_selectable(choice);
                        let loading = choice.state == "importing";
                        // El spinner solo informa de que el modelo aún no se
                        // puede usar: `baking_tiers` se ve como cualquier otro.
                        ui.horizontal(|ui| {
                            if loading {
                                ui.add(egui::Spinner::new().size(12.0));
                            }
                            // Ocupa todo el ancho de la opción: el click debe
                            // funcionar en cualquier punto de la fila, no solo
                            // sobre el texto del nombre.
                            let width = ui.available_width();
                            let response = ui.add_enabled(
                                selectable,
                                egui::Button::selectable(
                                    picker.selected.as_deref() == Some(choice.path.as_str()),
                                    choice.label.clone(),
                                )
                                .frame(false)
                                .min_size(Vec2::new(width, 0.0)),
                            );
                            // `add_enabled` ya marca el Response como deshabilitado;
                            // la guarda extra evita cualquier selección residual.
                            if selectable && response.clicked() {
                                changed = Some(choice.path.clone());
                            }
                        });
                    }
                });
            if let Some(path) = changed {
                picker.selected = Some(path);
            }

            ui.add_space(12.0);
            // Se renderiza siempre, pero solo se habilita con un modelo elegido.
            if widgets::modal_button(
                ui,
                icons::CUBE,
                &t(locale, "Replace with this model"),
                widgets::ModalButtonStyle::Primary,
                ui.available_width(),
                picker.selected.is_some(),
            ) && let Some(path) = picker.selected.clone()
                && picker
                    .choices
                    .iter()
                    .find(|choice| choice.path == path)
                    .is_some_and(choice_is_selectable)
            {
                let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                commands.push(json!({
                    "cmd": "replace_entity_model", "id": id, "path": path
                }));
                close = true;
            }
        });

    if !close {
        app.entity_properties.model_picker = Some(picker);
    } else {
        // Confirmado: no se reabre el inspector (la X del picker sí lo hará).
        app.entity_properties.reopen_after_model_picker = false;
    }
    for command in commands {
        app.send_engine(command);
    }
}
