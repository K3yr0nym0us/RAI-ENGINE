//! Ventana nativa para dividir un archivo con varias variantes en modelos
//! separados.

use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::model_split::ModelSplitRow;
use crate::editor::theme;

use super::widgets;

// `character` queda fuera: las variantes se hornean sin la pose jugador
// (`play_parts`) y el modelo no podría usarse como personaje.
const CATEGORY_OPTIONS: [(&str, &str); 7] = [
    ("environment", "Environment"),
    ("object", "Object"),
    ("weapon", "Weapon"),
    ("projectile", "Projectile"),
    ("animal", "Animal"),
    ("creature", "Creature"),
    ("", "None"),
];

fn labels(rows: &[ModelSplitRow]) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    for row in rows {
        if !row.include || row.variant.trim().is_empty() {
            continue;
        }
        let variant = row.variant.trim().to_string();
        if !labels.contains(&variant) {
            labels.push(variant);
        }
    }
    labels
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if !app.model_split.open {
        return;
    }
    let locale = app.cli.locale;
    let mut state = std::mem::take(&mut app.model_split);
    let mut confirm = false;
    let mut whole = false;
    let mut cancel = false;
    let mut one_per_part = false;
    let mut merge_all = false;

    let frame = egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.label(
                RichText::new(tr(locale, "Import model variants"))
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr(
                    locale,
                    "Several variants were detected in the file. Assign the same variant name to the parts that belong to the same model; each variant is imported as an independent resource.",
                ))
                .size(12.0)
                .color(theme::TEXT),
            );
            ui.add_space(6.0);
            widgets::tiny(
                ui,
                &format!(
                    "{} · {} {}",
                    state.base_name,
                    state.rows.len(),
                    tr(locale, "parts")
                ),
            );
            ui.add_space(8.0);

            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for row in &mut state.rows {
                        ui.horizontal(|ui| {
                            widgets::switch_value(ui, &mut row.include, "");
                            let label = if row.triangles > 0 {
                                format!("{} ({})", row.name, row.triangles)
                            } else {
                                row.name.clone()
                            };
                            let mut info = String::new();
                            if !row.node.is_empty() && row.node != row.name {
                                info.push_str(&format!("node: {}\n", row.node));
                            }
                            if let Some(material) = row.material.as_deref() {
                                info.push_str(&format!("material: {material}\n"));
                            }
                            info.push_str(&format!(
                                "x {:.2}..{:.2}  y {:.2}..{:.2}  z {:.2}..{:.2}",
                                row.min[0], row.max[0], row.min[1], row.max[1], row.min[2],
                                row.max[2],
                            ));
                            ui.label(RichText::new(label).size(12.0).color(theme::TEXT))
                                .on_hover_text(info);
                            ui.add_space(6.0);
                            widgets::text_field_sized(
                                ui,
                                240.0,
                                &mut row.variant,
                                tr(locale, "Variant name"),
                            );
                        });
                    }
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::modal_button(
                    ui,
                    icons::CUBE,
                    tr(locale, "One variant per part"),
                    widgets::ModalButtonStyle::Secondary,
                    180.0,
                    true,
                ) {
                    one_per_part = true;
                }
                if widgets::modal_button(
                    ui,
                    icons::CUBE,
                    tr(locale, "Merge all"),
                    widgets::ModalButtonStyle::Secondary,
                    120.0,
                    true,
                ) {
                    merge_all = true;
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            let variant_labels = labels(&state.rows);
            let default_category = state.default_category.clone();
            for label in &variant_labels {
                state
                    .categories
                    .entry(label.clone())
                    .or_insert_with(|| default_category.clone());
            }
            egui::ScrollArea::vertical()
                .id_salt("model_split_categories")
                .max_height(200.0)
                .show(ui, |ui| {
                    for label in variant_labels {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&label)
                                    .size(12.5)
                                    .strong()
                                    .color(theme::TEXT),
                            );
                            ui.add_space(8.0);
                            let mut selected = state.categories.get(&label).cloned().flatten();
                            let options: Vec<(String, String)> = CATEGORY_OPTIONS
                                .iter()
                                .map(|(value, text)| {
                                    (value.to_string(), tr(locale, text).to_string())
                                })
                                .collect();
                            if widgets::combo_string(
                                ui,
                                &format!("model_split_category_{label}"),
                                180.0,
                                &options,
                                &mut selected,
                            ) {
                                state.categories.insert(label.clone(), selected);
                            }
                        });
                    }
                });

            if let Some(error) = state.error.as_deref() {
                ui.add_space(6.0);
                let message = if error == "Select at least one part" {
                    tr(locale, "Select at least one part")
                } else {
                    error
                };
                ui.label(RichText::new(message).size(12.0).color(theme::DANGER));
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::modal_button(
                    ui,
                    icons::CHECK,
                    tr(locale, "Import variants"),
                    widgets::ModalButtonStyle::Primary,
                    150.0,
                    true,
                ) {
                    confirm = true;
                }
                if widgets::modal_button(
                    ui,
                    icons::CUBE,
                    tr(locale, "Import whole file"),
                    widgets::ModalButtonStyle::Secondary,
                    160.0,
                    true,
                ) {
                    whole = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::X,
                        tr(locale, "Cancel"),
                        widgets::ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        cancel = true;
                    }
                });
            });
        });
    state.content_height = frame.response.rect.height().max(ui.min_rect().height());

    if one_per_part {
        for (position, row) in state.rows.iter_mut().enumerate() {
            let base = if row.name.trim().is_empty() {
                format!("Part {}", position + 1)
            } else {
                row.name.trim().to_string()
            };
            row.variant = base;
        }
    }
    if merge_all {
        let base = state.base_name.clone();
        for row in &mut state.rows {
            row.variant = base.clone();
        }
    }

    if confirm {
        app.model_split = state;
        app.import_model_variants();
    } else if whole {
        if let Some(pending) = state.pending.clone() {
            app.model_split = state;
            app.import_model_whole(pending);
        } else {
            app.model_split = state;
        }
    } else if cancel {
        app.cancel_model_split();
    } else {
        app.model_split = state;
    }
}
