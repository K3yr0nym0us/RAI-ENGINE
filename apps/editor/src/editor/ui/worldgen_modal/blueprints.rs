use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::theme;
use crate::editor::worldgen;

use super::super::{accordion, widgets};
use super::common::{
    Btn, FIELD_LABEL_HEIGHT, SIDE_PANEL_MIN_HEIGHT, bootstrap_button, fieldset, t,
    uint_field_with_icon,
};
use super::textures::{biome_texture_name, sync_biome_scatter_to_project};

fn scatter_fields(
    ui: &mut egui::Ui,
    locale: crate::editor::cli::Locale,
    rules: &mut worldgen::ScatterRules,
) {
    widgets::top_row(ui, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let col = (ui.available_width() - gap * 2.0) / 3.0;
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Max instances"),
                    &mut rules.max_instances,
                    0,
                    u32::MAX,
                )
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Min distance (m)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.min_distance)
                            .range(0.0..=1000.0)
                            .speed(0.5)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Density %"),
                    &mut rules.density,
                    0,
                    100,
                )
            },
        );
    });
    ui.add_space(6.0);
    widgets::top_row(ui, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let col = (ui.available_width() - gap * 2.0) / 3.0;
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Max slope (°)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.max_slope_deg)
                            .range(0.0..=90.0)
                            .speed(1.0)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Min altitude (m)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.altitude_min)
                            .range(-1000.0..=10000.0)
                            .speed(1.0)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Max altitude (m)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.altitude_max)
                            .range(-1000.0..=10000.0)
                            .speed(1.0)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
    });
    ui.add_space(6.0);
    widgets::top_row(ui, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let col = (ui.available_width() - gap * 2.0) / 3.0;
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Min scale %"),
                    &mut rules.scale_min,
                    0,
                    1000,
                )
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Max scale %"),
                    &mut rules.scale_max,
                    0,
                    1000,
                )
            },
        );
    });
    ui.add_space(6.0);
    widgets::top_row(ui, |ui| {
        widgets::switch_value(ui, &mut rules.random_rotation, "");
        ui.label(
            RichText::new(t(locale, "Random rotation"))
                .size(12.0)
                .color(theme::TEXT),
        );
        ui.add_space(8.0);
        widgets::switch_value(ui, &mut rules.cluster_enabled, "");
        ui.label(
            RichText::new(t(locale, "Clusters"))
                .size(12.0)
                .color(theme::TEXT),
        );
    });
    if rules.cluster_enabled {
        ui.add_space(6.0);
        widgets::top_row(ui, |ui| {
            ui.label(
                RichText::new(t(locale, "Cluster size"))
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.add(
                egui::DragValue::new(&mut rules.cluster_size)
                    .range(2..=1000)
                    .speed(1.0),
            );
        });
    }
}

pub(super) fn distribute_blueprints(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    fieldset(
        ui,
        &t(locale, "Distribute across the world"),
        false,
        SIDE_PANEL_MIN_HEIGHT,
        |ui| {
            let active_indices: Vec<usize> = (0..5)
                .filter(|index| app.worldgen.panel.biomes[*index])
                .collect();
            if active_indices.is_empty() {
                ui.label(
                    RichText::new(t(locale, "Enable a biome to distribute environment models"))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                return;
            }
            if app.worldgen.library_path.is_none() {
                ui.label(
                    RichText::new(t(locale, "Worldgen plugin not installed"))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add_space(6.0);
            }

            egui::ScrollArea::vertical()
                .id_salt("worldgen_scatter_biomes_scroll")
                .max_height(460.0)
                .show(ui, |ui| {
                    let mut changed = false;
                    for biome_index in active_indices {
                        let biome_name = biome_texture_name(biome_index, locale);
                        let open = app.worldgen.open_scatter_biome == Some(biome_index);
                        let model_count =
                            app.worldgen.panel.biome_scatter_entries[biome_index].len();
                        let header = format!("{biome_name} ({model_count})");
                        let response = accordion::item(
                            ui,
                            egui::Id::new(("worldgen_scatter_biome", biome_index)),
                            0,
                            open,
                            |ui, openness| {
                                accordion::header(ui, icons::CUBE, &header, open, openness, 0)
                            },
                            |ui| {
                                let options = worldgen::worldgen_env_models_for_biome(biome_index);
                                if options.is_empty() {
                                    ui.label(
                                        RichText::new(t(
                                            locale,
                                            "No environment models available for this biome",
                                        ))
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED),
                                    );
                                    return;
                                }

                                if bootstrap_button(
                                    ui,
                                    icons::PLUS,
                                    &t(locale, "Add model"),
                                    Btn::Primary,
                                    110.0,
                                    true,
                                    false,
                                ) {
                                    let next_n =
                                        app.worldgen.panel.biome_scatter_entries[biome_index].len();
                                    let model_id = options
                                        .iter()
                                        .copied()
                                        .find(|candidate| {
                                            !app.worldgen.panel.biome_scatter_entries[biome_index]
                                                .iter()
                                                .any(|entry| entry.model_id == *candidate)
                                        })
                                        .unwrap_or(options[0]);
                                    app.worldgen.panel.biome_scatter_entries[biome_index].push(
                                        worldgen::BiomeScatterEntry {
                                            id: format!("wg-biome-{biome_index}-{next_n}"),
                                            model_id: model_id.to_string(),
                                            rules: worldgen::model_scatter_rules(
                                                model_id,
                                                biome_index,
                                            ),
                                        },
                                    );
                                    changed = true;
                                }
                                ui.add_space(8.0);

                                let mut remove_at: Option<usize> = None;
                                let entries_len =
                                    app.worldgen.panel.biome_scatter_entries[biome_index].len();
                                let mut entry_index = 0usize;
                                while entry_index < entries_len {
                                    let entry_id = app.worldgen.panel.biome_scatter_entries
                                        [biome_index][entry_index]
                                        .id
                                        .clone();
                                    let selected_model = app.worldgen.panel.biome_scatter_entries
                                        [biome_index][entry_index]
                                        .model_id
                                        .clone();
                                    let selected_label =
                                        worldgen::worldgen_env_model(&selected_model)
                                            .map(|model| model.name.to_string())
                                            .unwrap_or_else(|| selected_model.clone());

                                    ui.horizontal(|ui| {
                                        egui::ComboBox::from_id_salt((
                                            "worldgen_biome_model_entry",
                                            biome_index,
                                            entry_id.as_str(),
                                        ))
                                        .width((ui.available_width() - 34.0).max(120.0))
                                        .selected_text(selected_label)
                                        .show_ui(
                                            ui,
                                            |ui| {
                                                for model_id in options {
                                                    let Some(model) =
                                                        worldgen::worldgen_env_model(model_id)
                                                    else {
                                                        continue;
                                                    };
                                                    let is_selected = selected_model == model.id;
                                                    if ui
                                                        .selectable_label(is_selected, model.name)
                                                        .clicked()
                                                    {
                                                        let entry = &mut app
                                                            .worldgen
                                                            .panel
                                                            .biome_scatter_entries[biome_index]
                                                            [entry_index];
                                                        entry.model_id = model.id.to_string();
                                                        entry.rules = worldgen::model_scatter_rules(
                                                            model.id,
                                                            biome_index,
                                                        );
                                                        changed = true;
                                                    }
                                                }
                                            },
                                        );

                                        if widgets::icon_action(
                                            ui,
                                            icons::TRASH,
                                            20.0,
                                            theme::DANGER,
                                            &t(locale, "Remove model"),
                                        ) {
                                            remove_at = Some(entry_index);
                                        }
                                    });

                                    ui.add_space(4.0);
                                    let rules = &mut app.worldgen.panel.biome_scatter_entries
                                        [biome_index][entry_index]
                                        .rules;
                                    scatter_fields(ui, locale, rules);

                                    if entry_index + 1 < entries_len {
                                        ui.add_space(8.0);
                                        ui.separator();
                                        ui.add_space(4.0);
                                    }
                                    entry_index += 1;
                                }

                                if let Some(remove_at) = remove_at
                                    && remove_at
                                        < app.worldgen.panel.biome_scatter_entries[biome_index]
                                            .len()
                                {
                                    app.worldgen.panel.biome_scatter_entries[biome_index]
                                        .remove(remove_at);
                                    changed = true;
                                }
                            },
                        );
                        if response.clicked() {
                            app.worldgen.open_scatter_biome =
                                if open { None } else { Some(biome_index) };
                        }
                        ui.add_space(4.0);
                    }
                    if changed {
                        sync_biome_scatter_to_project(app);
                    }
                });
        },
    );
}
