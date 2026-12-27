//! Formulario de definición de un tooltip de interacción, renderizable en
//! cualquier `ui` (ventana nativa coexistente con la de propiedades de la
//! entidad; el borrador en curso sigue viviendo en `left_sidebar.tooltip_draft`).

use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::ui::widgets;

use egui_phosphor::regular as icons;

/// Ventana nativa del editor de definición (slot coexistente con el inspector
/// de entidad): pinta el formulario en su propio marco y aplica Guardar como
/// siempre; la asignación a la entidad la resuelve su vista al volver.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let mut save_clicked = false;
    let mut open_node = false;
    // Sin scroll: el formulario se pinta directo sobre la ventana. El alto
    // se mide desde el INTERIOR del Frame (`min_rect` del ui interno, que
    // crece con el cursor más allá del alto actual de la ventana) + los
    // márgenes del Frame (16+16): así la medida es el formulario completo y
    // no el alto de la ventana tal cual está (punto fijo falso si se midiera
    // el recto de respuesta del Frame, recortado por el max_rect padre).
    let mut content_height = 0.0;
    egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            let outcome = definition_form(ui, app);
            save_clicked = outcome.save_clicked;
            open_node = outcome.open_node;
            content_height = ui.min_rect().height();
        });
    app.tooltip_content_height = content_height + 32.0;

    if open_node {
        open_node_editor(app);
    }
    if save_clicked {
        let _ = save_tooltip_draft(app);
        app.left_sidebar.tooltip_modal_open = false;
        app.left_sidebar.tooltip_draft = Default::default();
    }
}

/// Resultado de pintar el formulario: guardar pulsado / abrir grafo de nodos.
pub(crate) struct TooltipFormOutcome {
    pub save_clicked: bool,
    pub open_node: bool,
}

/// Pinta el formulario de definición sobre el borrador de la sidebar. El
/// guardado lo ejecuta el llamante con [`save_tooltip_draft`].
pub(crate) fn definition_form(ui: &mut egui::Ui, app: &mut EditorApp) -> TooltipFormOutcome {
    let locale: Locale = app.cli.locale;
    let mut save = false;
    let mut open_node = false;

    {
        let draft = &mut app.left_sidebar.tooltip_draft;
        field(ui, tr(locale, "Name"), &mut draft.name);

        // Activación y uso único comparten línea, mitad para cada una.
        ui.columns(2, |columns| {
            columns[0].add_space(6.0);
            columns[0].label(
                egui::RichText::new(tr(locale, "Activation mode"))
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
            // Reserva la misma altura que el label de la izquierda.
            columns[1].label(egui::RichText::new(" ").size(11.0));
            columns[0].horizontal(|ui| {
                ui.radio_value(&mut draft.trigger, "press".to_string(), tr(locale, "Press"));
                ui.radio_value(&mut draft.trigger, "hold".to_string(), tr(locale, "Hold"));
            });
            let once = columns[1].checkbox(&mut draft.once, tr(locale, "Only once"));
            once.on_hover_text(tr(
                locale,
                "After one use, the entity no longer responds in this session.",
            ));
        });

        // Tecla 25%, acción 37,5%, script/nodo 37,5%. `columns` reparte a
        // partes iguales, así que se reparten los anchos a mano.
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let total = ui.available_width() - 2.0 * gap;
            let key_w = total * 0.15;
            let action_w = total * 0.375;
            let script_w = total * 0.475;
            const ROW_H: f32 = 56.0;
            let top = egui::Layout::top_down(egui::Align::Min);

            ui.allocate_ui_with_layout(egui::vec2(key_w, ROW_H), top, |ui| {
                key_field(ui, tr(locale, "Key"), &mut draft.key);
            });

            ui.allocate_ui_with_layout(egui::vec2(action_w, ROW_H), top, |ui| {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr(locale, "Action type"))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                egui::ComboBox::from_id_salt("tooltip_action")
                    .width(ui.available_width())
                    .selected_text(match draft.action.as_str() {
                        "animation" => tr(locale, "Animation"),
                        "node" => tr(locale, "Nodes"),
                        _ => tr(locale, "Rhai script"),
                    })
                    .show_ui(ui, |ui| {
                        for (value, label) in [
                            ("script", tr(locale, "Rhai script")),
                            ("animation", tr(locale, "Animation")),
                            ("node", tr(locale, "Nodes")),
                        ] {
                            ui.selectable_value(&mut draft.action, value.to_string(), label);
                        }
                    });
            });

            ui.allocate_ui_with_layout(egui::vec2(script_w, ROW_H), top, |third| {
                let is_script = draft.action != "node" && draft.action != "animation";
                let is_node = draft.action == "node";
                let is_animation = draft.action == "animation";
                let has_ref = !draft.action_ref_name.trim().is_empty();
                third.add_space(6.0);
                if is_animation {
                    third.label(
                        egui::RichText::new(tr(locale, "Animation ID"))
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );
                    third.add(
                        egui::TextEdit::singleline(&mut draft.animation_id)
                            .desired_width(f32::INFINITY)
                            .hint_text(tr(locale, "Animation ID")),
                    );
                } else if is_script || is_node {
                    third.label(
                        egui::RichText::new(if is_script {
                            tr(locale, "Script")
                        } else {
                            tr(locale, "Node")
                        })
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                    );
                    if !has_ref {
                        let label = if is_script {
                            tr(locale, "Load script")
                        } else {
                            tr(locale, "Create node")
                        };
                        if widgets::modal_button(
                            third,
                            if is_script {
                                icons::FILE_CODE
                            } else {
                                icons::NETWORK
                            },
                            label,
                            widgets::ModalButtonStyle::Secondary,
                            third.available_width(),
                            true,
                        ) {
                            if is_script {
                                load_script_into(draft, locale);
                            } else {
                                open_node = true;
                            }
                        }
                    } else {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .corner_radius(4)
                            .stroke(egui::Stroke::new(1.0, theme::BORDER))
                            .show(third, |ui| {
                                ui.horizontal(|ui| {
                                    let w = (ui.available_width() - 44.0).max(0.0);
                                    ui.add_sized(
                                        [w, 20.0],
                                        egui::Label::new(
                                            egui::RichText::new(&draft.action_ref_name)
                                                .size(12.0)
                                                .color(theme::TEXT),
                                        )
                                        .truncate(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            if widgets::icon_action(
                                                ui,
                                                icons::TRASH,
                                                18.0,
                                                theme::DANGER,
                                                tr(locale, "Remove"),
                                            ) {
                                                app.left_sidebar.pending_remove_tooltip_script =
                                                    true;
                                            }
                                            if widgets::icon_action(
                                                ui,
                                                icons::PENCIL,
                                                18.0,
                                                theme::INFO,
                                                tr(locale, "Edit"),
                                            ) {
                                                if is_script {
                                                    app.left_sidebar.tooltip_script_editor =
                                                        Some((
                                                            draft.action_ref_name.clone(),
                                                            draft.action_ref_source.clone(),
                                                        ));
                                                } else {
                                                    open_node = true;
                                                }
                                            }
                                        },
                                    );
                                });
                            });
                    }
                }
            });
        });

        // Distancias en la misma línea.
        ui.columns(2, |columns| {
            field(
                &mut columns[0],
                tr(locale, "Spawn distance min"),
                &mut draft.max_distance,
            );
            field(
                &mut columns[1],
                tr(locale, "Spawn distance max"),
                &mut draft.tooltip_distance,
            );
        });

        section_label(ui, tr(locale, "Highlight aura"));
        ui.columns(2, |columns| {
            columns[0].checkbox(&mut draft.highlight, tr(locale, "Highlight entity"));
            columns[1].horizontal(|ui| {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr(locale, "Highlight color"))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.color_edit_button_srgb(&mut draft.highlight_color);
            });
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        let can_save = !draft.name.trim().is_empty();
        if widgets::modal_button_bold(
            ui,
            icons::FLOPPY_DISK,
            tr(locale, "Update tooltip"),
            widgets::ModalButtonStyle::Primary,
            ui.available_width(),
            can_save,
        ) {
            save = true;
        }
    }
    TooltipFormOutcome {
        save_clicked: save,
        open_node,
    }
}

/// Guarda el borrador en el registro del proyecto (upsert por id) y lo
/// sincroniza al motor, como hacía la ventana nativa. El propietario viaja
/// en el propio borrador (`owner_entity_id`, fijado por la entidad que abrió
/// el editor; `None` = definición legada/global). Devuelve el id.
pub(crate) fn save_tooltip_draft(app: &mut EditorApp) -> String {
    let draft = app.left_sidebar.tooltip_draft.clone();
    let id = if draft.id.trim().is_empty() {
        format!(
            "tt_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or_default()
        )
    } else {
        draft.id.clone()
    };
    let mut value = draft.to_value();
    value["id"] = Value::String(id.clone());
    if let Some(owner) = draft.owner_entity_id {
        value["owner_entity_id"] = json!(owner);
    }
    let list = &mut app.project_state.interaction_tooltips;
    if let Some(existing) = list
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        *existing = value;
    } else {
        list.push(value);
    }
    app.send_engine(crate::editor::ui::sidebar_left::sync_command(app));
    app.push_log("[Tooltip] Guardado", false);
    id
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(label)
            .size(11.0)
            .color(theme::TEXT_MUTED),
    );
    ui.add(
        egui::TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .hint_text(label),
    );
    ui.add_space(6.0);
}

fn key_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    *value = value.to_uppercase();
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(label)
            .size(11.0)
            .color(theme::TEXT_MUTED),
    );
    ui.add(
        egui::TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .hint_text(label),
    );
    *value = value.to_uppercase();
}

fn section_label(ui: &mut egui::Ui, label: &str) {
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(label)
            .size(11.0)
            .strong()
            .color(theme::TEXT),
    );
    ui.add_space(2.0);
}

/// Abre el diálogo nativo para cargar un script Rhai en el tooltip.
fn load_script_into(
    draft: &mut crate::editor::ui::sidebar_left::TooltipDraft,
    locale: crate::editor::cli::Locale,
) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter(
            crate::editor::i18n::tr(locale, "Rhai script"),
            &["rhai", "rs"],
        )
        .pick_file()
    else {
        return;
    };
    let Ok(source) = std::fs::read_to_string(&path) else {
        return;
    };
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("script")
        .to_string();
    draft.action_ref_name = name;
    draft.action_ref_source = source;
}

/// Abre el editor de nodos apuntando al tooltip que se está editando.
pub(crate) fn open_node_editor(app: &mut EditorApp) {
    let draft = &app.left_sidebar.tooltip_draft;
    let name = if draft.action_ref_name.trim().is_empty() {
        draft.name.clone()
    } else {
        draft.action_ref_name.clone()
    };
    let tooltip_id = draft.id.clone();
    app.left_sidebar.tooltip_draft.action_ref_name = name.clone();
    app.visual_script.open = true;
    app.visual_script.context = crate::editor::visual_script::GraphContext::Entity;
    app.visual_script.entity_id = None;
    app.visual_script.scene_id = None;
    app.visual_script.tooltip_target = Some(tooltip_id);
    app.visual_script.tooltip_name = name;
    app.visual_script.loaded = false;
    app.visual_script.error = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regresión de la ventana recortada: montada en una ventana corta
    /// (440×320, su tamaño inicial nativo) el alto medido debe converger al
    /// alto COMPLETO del formulario (> 320) y quedarse estable, no clavarse
    /// en el alto de la ventana inicial. Réplica headless con `show_in_window`
    /// real, patrón del test del panel de logs.
    #[test]
    fn tooltip_window_height_measures_full_form_from_short_window() {
        let ctx = egui::Context::default();
        rai_engine_ui::theme::apply(&ctx);
        let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
        // Borrador completo (script asignado, como al editar): el formulario
        // entero —distancias, highlight y botones— debe caber en la medida.
        app.left_sidebar.tooltip_draft = crate::editor::ui::sidebar_left::TooltipDraft {
            id: "tt_test".to_string(),
            name: "Prueba".to_string(),
            action_ref_name: "script_prueba".to_string(),
            action_ref_source: "fn on_interact(target, actor) {}".to_string(),
            ..Default::default()
        };

        let mut heights = Vec::new();
        for _ in 0..5 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(440.0, 320.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        show_in_window(ui, &mut app);
                    });
            })
            .drop_without_applying_deltas();
            heights.push(app.tooltip_content_height);
        }
        println!("tooltip_content_height por frame: {heights:?}");
        let last = *heights.last().expect("frames pintados");
        // Crece más allá de la ventana inicial de 320 (el formulario completo
        // mide ~500+) y se queda estable entre los dos últimos frames.
        assert!(
            last > 352.0,
            "el alto medido se clavó en la ventana inicial: {heights:?}"
        );
        let prev = heights[heights.len() - 2];
        assert!(
            (last - prev).abs() < 1.0,
            "el alto no converge (sigue creciendo por frame): {heights:?}"
        );
    }
}
