//! Ventana nativa para enviar una animación a otro personaje.
//!
//! Esqueleto (skill egui-spatial-layout-design): superficie = modal nativa,
//! referencia = `model_library_modal` (rejilla de tarjetas con miniatura) +
//! `delete_scene_modal` (pie con separador y acciones a la derecha).
//! Cajas, de arriba abajo: `modal_panel` (16 px) → título → pista del clip
//! → ScrollArea que posee SOLO la rejilla → separador → pie de acciones
//! (primaria primero en `right_to_left`, luego secundaria). Fases en una
//! sola ventana: elegir destino → confirmar → esperando resultado → error
//! del gate. Cerrar con la X equivale a cancelar (lo resuelve el host).

use std::collections::HashSet;

use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::assets::{
    AssetEntry, EntityAssetRef, asset_reference_matches, collect_entity_asset_refs,
};
use crate::editor::cli::Locale;
use crate::editor::entity_properties::{
    AnimationSendDraft, AnimationSendPhase, AnimationSendTarget,
};
use crate::editor::i18n::tr;
use crate::editor::model_thumbnails::{THUMBNAIL_SIZE, ThumbnailState};
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};
use super::model_library_modal::truncated_name;

/// Tarjeta de destino: misma huella que la biblioteca de modelos.
const CARD_SIZE: f32 = 104.0;
/// Reserva vertical del pie (separador + hueco + botones) para acotar la
/// rejilla sin que el pie quede fuera de la ventana fija.
const FOOTER_RESERVE: f32 = 64.0;
/// Alto mínimo útil de la rejilla con scroll.
const MIN_GRID_HEIGHT: f32 = 120.0;
/// Aire superior del estado vacío dentro de la rejilla.
const EMPTY_STATE_PAD: f32 = 24.0;

/// `true` cuando la entrada de biblioteca es de categoría personaje según
/// la normalización del motor (`normalize_model_library_category`). El
/// bundled del jugador registra `category: character`, así que entra sin
/// casos especiales por nombre.
pub(crate) fn model_entry_is_character(entry: &AssetEntry) -> bool {
    rai_engine_3d::ipc::normalize_model_library_category(entry.category.as_deref()).as_deref()
        == Some("character")
}

/// Entrada de biblioteca que casa con alguna de las referencias de modelo
/// de una entidad (`model_id`, ruta fuente o `.raiasset`), con el mismo
/// matching que usa el resto del editor (`asset_reference_matches`).
pub(crate) fn find_model_entry<'a>(
    models: &'a [AssetEntry],
    references: &[&str],
) -> Option<&'a AssetEntry> {
    models
        .iter()
        .find(|model| references.iter().any(|r| asset_reference_matches(r, model)))
}

/// Destinos elegibles del picker: entidades personaje (su modelo es de
/// categoría `character`) de la escena actual, excluida la entidad origen.
/// `scene_ids = None` significa «sin filtro de escena» (respaldo cuando el
/// espejo del proyecto aún no conoce la escena activa).
pub(crate) fn character_entity_targets(
    refs: &[EntityAssetRef],
    models: &[AssetEntry],
    source_entity_id: u64,
    scene_ids: Option<&HashSet<u64>>,
) -> Vec<AnimationSendTarget> {
    let mut targets = Vec::new();
    for entity in refs {
        if entity.entity_id == source_entity_id {
            continue;
        }
        if let Some(scene_ids) = scene_ids
            && !scene_ids.contains(&entity.entity_id)
        {
            continue;
        }
        let references: Vec<&str> = entity
            .references
            .iter()
            .map(String::as_str)
            .filter(|r| !r.trim().is_empty())
            .collect();
        let Some(model) = find_model_entry(models, &references) else {
            continue;
        };
        if !model_entry_is_character(model) {
            continue;
        }
        targets.push(AnimationSendTarget {
            entity_id: entity.entity_id,
            entity_name: entity.name.clone(),
            model_name: model.name.clone(),
            model_id: model.model_id.clone(),
        });
    }
    targets
}

/// Ids de entidad de la escena activa según el espejo del proyecto
/// (entidades + jugador). `None` si la escena no está en el espejo.
fn current_scene_entity_ids(app: &EditorApp) -> Option<HashSet<u64>> {
    let active = if app.scenes.active_scene_id != 0 {
        Some(app.scenes.active_scene_id)
    } else {
        app.project_state.active_scene_id
    }?;
    let scene = app
        .project_state
        .scenes
        .iter()
        .find(|scene| scene.get("id").and_then(Value::as_u64) == Some(active))?;
    let mut ids = HashSet::new();
    let mut push = |entity: &Value| {
        if let Some(id) = entity.get("id").and_then(Value::as_u64) {
            ids.insert(id);
        }
    };
    if let Some(list) = scene.get("entities").and_then(Value::as_array) {
        for entity in list {
            push(entity);
        }
    }
    match scene.get("player") {
        Some(Value::Array(list)) => {
            for entity in list {
                push(entity);
            }
        }
        Some(player @ Value::Object(_)) => push(player),
        _ => {}
    }
    (!ids.is_empty()).then_some(ids)
}

/// Texto iError del gate/validación del motor, por código estable.
fn retarget_error_text(locale: Locale, reason_code: &str) -> String {
    match reason_code {
        "incompatible_rigs" => tr(
            locale,
            "These characters cannot share animations: both rigs must be compatible humanoids with the required bones and a non-IBM bind pose.",
        )
        .to_string(),
        "target_not_skinned" => {
            tr(locale, "The selected entity does not use a skinned character model.").to_string()
        }
        "source_unavailable" => {
            tr(locale, "The source character model could not be loaded.").to_string()
        }
        "entity_not_found" => {
            tr(locale, "The selected entity is no longer in the scene.").to_string()
        }
        _ => tr(locale, "The animation could not be sent.").to_string(),
    }
}

/// Tarjeta de destino: miniatura del modelo (caché por `model_id`, misma
/// ruta que la biblioteca), nombre de entidad y de modelo. `true` si se
/// pulsó.
fn target_card(
    ui: &mut egui::Ui,
    target: &AnimationSendTarget,
    thumbnails: &mut crate::editor::model_thumbnails::ModelThumbnailCache,
) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(CARD_SIZE, CARD_SIZE), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        egui::Color32::from_white_alpha(12)
    } else {
        egui::Color32::TRANSPARENT
    };
    let painter = ui.painter().clone();
    painter.rect(
        rect,
        egui::CornerRadius::same(8),
        fill,
        egui::Stroke::new(1.0, theme::OUTLINE_SECONDARY),
        egui::StrokeKind::Inside,
    );

    let preview_side = THUMBNAIL_SIZE as f32;
    let preview_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.min.y + 6.0 + preview_side * 0.5),
        egui::vec2(preview_side, preview_side),
    );
    let mut painted_texture = false;
    if let Some(model_id) = target.model_id.as_deref()
        && let Some(texture) = thumbnails.texture(ui.ctx(), model_id)
    {
        painter.image(
            texture.id(),
            preview_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        painted_texture = true;
    }
    if !painted_texture {
        let pending = target.model_id.as_deref().is_some_and(|model_id| {
            matches!(thumbnails.state(model_id), Some(ThumbnailState::Pending))
        });
        painter.text(
            preview_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::USER,
            egui::FontId::proportional(26.0),
            if pending {
                theme::TEXT_MUTED
            } else {
                theme::TEXT
            },
        );
    }

    painter.text(
        egui::pos2(rect.center().x, rect.max.y - 26.0),
        egui::Align2::CENTER_CENTER,
        truncated_name(&target.entity_name),
        egui::FontId::proportional(10.5),
        theme::TEXT,
    );
    painter.text(
        egui::pos2(rect.center().x, rect.max.y - 11.0),
        egui::Align2::CENTER_CENTER,
        truncated_name(&target.model_name),
        egui::FontId::proportional(9.5),
        theme::TEXT_MUTED,
    );

    let clicked = response.clicked();
    let _ = response.on_hover_text(format!("{}\n{}", target.entity_name, target.model_name));
    clicked
}

fn draft_target(draft: &AnimationSendDraft) -> Option<&AnimationSendTarget> {
    match &draft.phase {
        AnimationSendPhase::Confirm { target } | AnimationSendPhase::AwaitingResult { target } => {
            Some(target)
        }
        _ => None,
    }
}

/// Dibuja la ventana completa y aplica la decisión (elegir, confirmar,
/// cancelar o cerrar el error) sobre el estado del editor.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let Some(draft) = app.entity_properties.animation_send.clone() else {
        return;
    };
    let locale = app.cli.locale;
    let clip_display =
        crate::editor::entity_properties::animation_clip_display_name(&draft.clip_name);

    let picking = matches!(draft.phase, AnimationSendPhase::PickTarget);
    let targets = if picking {
        let refs = collect_entity_asset_refs(&app.project_state, app.selected_entity.as_ref());
        let scene_ids = current_scene_entity_ids(app);
        character_entity_targets(
            &refs,
            &app.assets.models,
            draft.source_entity_id,
            scene_ids.as_ref(),
        )
    } else {
        Vec::new()
    };
    if picking {
        // Miniaturas perezosas de los modelos destino (misma caché `pump`
        // que la biblioteca, presupuesto por frame incluido).
        let visible_ids: HashSet<String> = targets
            .iter()
            .filter_map(|target| target.model_id.clone())
            .collect();
        let visible: Vec<&AssetEntry> = app
            .assets
            .models
            .iter()
            .filter(|model| {
                model
                    .model_id
                    .as_deref()
                    .is_some_and(|id| visible_ids.contains(id))
            })
            .collect();
        for command in app
            .model_thumbnails
            .pump(&app.assets.models, visible.iter().copied())
        {
            app.send_engine(command);
        }
    }

    let mut picked: Option<AnimationSendTarget> = None;
    let mut confirm_send = false;
    let mut cancel = false;
    let mut close_error = false;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::modal_title(
            ui,
            &format!(
                "{} {}",
                icons::PAPER_PLANE,
                tr(locale, "Send to another character")
            ),
        );
        ui.add_space(8.0);

        match &draft.phase {
            AnimationSendPhase::PickTarget => {
                ui_kit::body_text(
                    ui,
                    tr(
                        locale,
                        "Select a character entity to receive this animation",
                    ),
                );
                ui.add_space(6.0);
                let grid_height = (ui.available_height() - FOOTER_RESERVE).max(MIN_GRID_HEIGHT);
                egui::ScrollArea::vertical()
                    .id_salt("animation_send_targets")
                    .max_height(grid_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if targets.is_empty() {
                            ui.add_space(EMPTY_STATE_PAD);
                            ui.vertical_centered(|ui| {
                                ui_kit::note(
                                    ui,
                                    tr(locale, "No other character entities in the scene"),
                                );
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                for target in &targets {
                                    if target_card(ui, target, &mut app.model_thumbnails) {
                                        picked = Some(target.clone());
                                    }
                                }
                            });
                        }
                    });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui_kit::modal_button(
                            ui,
                            icons::X,
                            tr(locale, "Cancel"),
                            ModalButtonStyle::Secondary,
                            100.0,
                            true,
                        ) {
                            cancel = true;
                        }
                    });
                });
            }
            AnimationSendPhase::Confirm { target } => {
                ui_kit::body_text(
                    ui,
                    &tr(locale, "Send '{clip}' to '{target}'?")
                        .replace("{clip}", clip_display)
                        .replace("{target}", &target.entity_name),
                );
                ui.add_space(6.0);
                ui_kit::note(
                    ui,
                    &tr(locale, "Character model: {model}").replace("{model}", &target.model_name),
                );
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui_kit::modal_button(
                            ui,
                            icons::PAPER_PLANE,
                            tr(locale, "Send"),
                            ModalButtonStyle::Primary,
                            130.0,
                            true,
                        ) {
                            confirm_send = true;
                        }
                        if ui_kit::modal_button(
                            ui,
                            icons::X,
                            tr(locale, "Cancel"),
                            ModalButtonStyle::Secondary,
                            100.0,
                            true,
                        ) {
                            cancel = true;
                        }
                    });
                });
            }
            AnimationSendPhase::AwaitingResult { .. } => {
                ui_kit::body_text(ui, tr(locale, "Sending…"));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let _ = ui_kit::modal_button(
                            ui,
                            icons::PAPER_PLANE,
                            tr(locale, "Send"),
                            ModalButtonStyle::Primary,
                            130.0,
                            false,
                        );
                        let _ = ui_kit::modal_button(
                            ui,
                            icons::X,
                            tr(locale, "Cancel"),
                            ModalButtonStyle::Secondary,
                            100.0,
                            false,
                        );
                    });
                });
            }
            AnimationSendPhase::Error { reason_code, .. } => {
                ui_kit::body_text(ui, &retarget_error_text(locale, reason_code));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui_kit::modal_button(
                            ui,
                            icons::X,
                            tr(locale, "Close"),
                            ModalButtonStyle::Secondary,
                            110.0,
                            true,
                        ) {
                            close_error = true;
                        }
                    });
                });
            }
        }
    });

    if let Some(target) = picked
        && let Some(draft) = app.entity_properties.animation_send.as_mut()
    {
        draft.phase = AnimationSendPhase::Confirm { target };
    }
    if confirm_send
        && let Some(draft) = app.entity_properties.animation_send.as_mut()
        && let Some(target) = draft_target(draft).cloned()
    {
        let command = json!({
            "cmd": "set_retarget_source",
            "target_id": target.entity_id,
            "source_model_id": draft.source_model_id,
            "clip_name": draft.clip_name,
            "clip_root_motion": draft.clip_root_motion,
        });
        draft.phase = AnimationSendPhase::AwaitingResult { target };
        app.send_engine(command);
    }
    if cancel || close_error {
        app.entity_properties.animation_send = None;
        app.entity_properties.open = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::assets::EntityAssetRef;

    fn model(name: &str, category: Option<&str>) -> AssetEntry {
        AssetEntry {
            name: name.to_string(),
            path: format!("C:/models/{name}.glb"),
            model_id: Some(format!("model_{name}")),
            asset: None,
            category: category.map(str::to_string),
            state: Some("ready".to_string()),
            scene_id: None,
        }
    }

    fn entity_ref(id: u64, name: &str, references: &[&str]) -> EntityAssetRef {
        EntityAssetRef {
            entity_id: id,
            name: name.to_string(),
            category: "object".to_string(),
            references: references.iter().map(|r| r.to_string()).collect(),
        }
    }

    #[test]
    fn model_entry_is_character_follows_library_category() {
        assert!(model_entry_is_character(&model("hero", Some("character"))));
        assert!(!model_entry_is_character(&model("rock", Some("object"))));
        assert!(!model_entry_is_character(&model("legacy", None)));
        assert!(!model_entry_is_character(&model("beast", Some("animal"))));
    }

    #[test]
    fn picker_targets_exclude_source_and_non_character_models() {
        let models = vec![
            model("hero", Some("character")),
            model("rock", Some("object")),
            model("sidekick", Some("character")),
        ];
        let refs = vec![
            // Origen: personaje, pero es la entidad que envía.
            entity_ref(1, "Hero", &["model_hero"]),
            // Destino válido: modelo personaje en la escena activa.
            entity_ref(2, "Sidekick", &["C:/models/sidekick.glb"]),
            // Modelo no personaje: fuera aunque la entidad sea scenery.
            entity_ref(3, "Rock", &["model_rock"]),
            // Personaje de otra escena: fuera con filtro de escena activa.
            entity_ref(4, "OtherSceneHero", &["model_hero"]),
            // Sin modelo en la biblioteca: fuera.
            entity_ref(5, "Ghost", &["missing.glb"]),
        ];
        let scene_ids: HashSet<u64> = [1, 2, 3, 5].into_iter().collect();
        let targets = character_entity_targets(&refs, &models, 1, Some(&scene_ids));
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].entity_id, 2);
        assert_eq!(targets[0].entity_name, "Sidekick");
        assert_eq!(targets[0].model_id.as_deref(), Some("model_sidekick"));

        // Sin filtro de escena, la entidad 4 (mismo modelo personaje) entra.
        let unfiltered = character_entity_targets(&refs, &models, 1, None);
        let ids: Vec<u64> = unfiltered.iter().map(|t| t.entity_id).collect();
        assert_eq!(ids, vec![2, 4]);
    }

    #[test]
    fn retarget_error_text_maps_reason_codes() {
        let locale = Locale::all()
            .find(|locale| locale.as_str() == "en")
            .expect("english catalog");
        let incompatible = retarget_error_text(locale, "incompatible_rigs");
        assert!(incompatible.contains("humanoids"), "{incompatible}");
        assert!(retarget_error_text(locale, "target_not_skinned").contains("skinned"));
        assert!(!retarget_error_text(locale, "unknown_code").is_empty());
    }
}
