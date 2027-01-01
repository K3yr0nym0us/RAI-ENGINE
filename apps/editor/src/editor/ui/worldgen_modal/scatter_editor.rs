//! Native window with the scatter rules of one model of one biome.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::worldgen;

use super::super::number_draft::NumberDraft;
use super::super::widgets::{self, ModalButtonStyle};
use super::common::limited_slider;
use super::textures::sync_biome_scatter_to_project;

/// Width of the footer button.
const DONE_WIDTH: f32 = 110.0;
/// Width of the blend height field.
const BLEND_HEIGHT_WIDTH: f32 = 84.0;
/// Same limit as the engine.
pub(crate) const MAX_BLEND_HEIGHT: f32 = 2.0;

/// Window title: the action plus the translated model name.
pub(crate) fn scatter_editor_title(app: &EditorApp) -> String {
    let locale = app.cli.locale;
    let name = app
        .worldgen
        .scatter_editor
        .as_ref()
        .and_then(|editor| app.worldgen.panel.biome_scatter_entries[editor.biome].get(editor.index))
        .map(|entry| model_label(locale, &entry.model_id, &app.assets.models))
        .unwrap_or_default();
    format!("{}: {name}", tr(locale, "Edit model"))
}

/// Translated name of a catalog default or engine model, or its id when unknown.
pub(super) fn model_label(
    locale: Locale,
    model_id: &str,
    models: &[crate::editor::assets::AssetEntry],
) -> String {
    worldgen::worldgen_model_display_name(locale, model_id, models)
}

fn field(
    ui: &mut egui::Ui,
    label: &str,
    draft: &mut NumberDraft,
    value: f32,
    (min, max, step): (f32, f32, f32),
    salt: &str,
) -> Option<f32> {
    widgets::caption(ui, label);
    ui.add_space(4.0);
    let width = ui.available_width();
    let next = widgets::number_input_stepper(ui, width, draft, value, min, max, step, salt);
    ui.add_space(8.0);
    next
}

/// Body of the window. Edits apply to the entry as they are confirmed.
pub(crate) fn show_scatter_editor(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(editor_state) = app.worldgen.scatter_editor.as_ref() else {
        return;
    };
    let (biome, entry_index) = (editor_state.biome, editor_state.index);
    let current_model_id = app
        .worldgen
        .panel
        .biome_scatter_entries
        .get(biome)
        .and_then(|entries| entries.get(entry_index))
        .map(|entry| entry.model_id.clone())
        .unwrap_or_default();
    let mut ids = worldgen::worldgen_model_ids_for_biome(biome, &app.assets);
    if !current_model_id.trim().is_empty() && !ids.iter().any(|id| id == &current_model_id) {
        ids.push(current_model_id);
    }
    let names: Vec<String> = ids
        .iter()
        .map(|id| model_label(locale, id, &app.assets.models))
        .collect();
    let worldgen::WorldGenState {
        panel,
        scatter_editor,
        ..
    } = &mut app.worldgen;
    let Some(editor) = scatter_editor.as_mut() else {
        return;
    };
    let size = panel.size;
    let Some(entry) = panel.biome_scatter_entries[biome].get_mut(entry_index) else {
        *scatter_editor = None;
        return;
    };
    let mut changed = false;
    let mut reset_defaults = false;
    let mut done = false;
    let mut ground_blend = None;
    let mut collision_command = None;

    widgets::modal_panel(ui, |ui| {
        let mut selected = ids
            .iter()
            .position(|id| id == &entry.model_id)
            .unwrap_or_default();
        widgets::caption(ui, tr(locale, "Model"));
        ui.add_space(4.0);
        let width = ui.available_width();
        if widgets::select_index(ui, "worldgen_scatter_model", width, &names, &mut selected)
            && let Some(id) = ids.get(selected)
            && id != &entry.model_id
        {
            entry.model_id = id.clone();
            entry.rules = worldgen::model_scatter_rules_at_size(id, biome, size);
            entry.customized = false;
            reset_defaults = true;
            changed = true;
        }
        ui.add_space(10.0);

        let model_id = entry.model_id.clone();
        let rules = &mut entry.rules;
        let [
            _,
            distance,
            density,
            slope,
            low,
            high,
            small,
            big,
            cluster,
            blend,
        ] = &mut editor.drafts;
        let mut blend_changed = false;
        ui.columns(2, |columns| {
            let ui = &mut columns[0];
            widgets::caption(ui, tr(locale, "Max instances"));
            ui.add_space(4.0);
            let cap = worldgen::model_instance_cap(size, rules.min_distance);
            changed |= limited_slider(ui, locale, &mut rules.max_instances, cap);
            ui.add_space(8.0);
            if let Some(value) = field(
                ui,
                tr(locale, "Density %"),
                density,
                rules.density as f32,
                (0.0, 100.0, 1.0),
                "scatter_density",
            ) {
                rules.density = value.round() as u32;
                changed = true;
            }
            if let Some(value) = field(
                ui,
                tr(locale, "Min altitude (m)"),
                low,
                rules.altitude_min,
                (-1000.0, 10_000.0, 1.0),
                "scatter_altitude_min",
            ) {
                rules.altitude_min = value;
                changed = true;
            }
            if let Some(value) = field(
                ui,
                tr(locale, "Min scale %"),
                small,
                rules.scale_min as f32,
                (0.0, 1000.0, 5.0),
                "scatter_scale_min",
            ) {
                rules.scale_min = value.round() as u32;
                changed = true;
            }

            let ui = &mut columns[1];
            if let Some(value) = field(
                ui,
                tr(locale, "Min distance (m)"),
                distance,
                rules.min_distance,
                (0.0, 1000.0, 0.5),
                "scatter_distance",
            ) {
                rules.min_distance = value;
                changed = true;
            }
            if let Some(value) = field(
                ui,
                tr(locale, "Max slope (°)"),
                slope,
                rules.max_slope_deg,
                (0.0, 90.0, 1.0),
                "scatter_slope",
            ) {
                rules.max_slope_deg = value;
                changed = true;
            }
            if let Some(value) = field(
                ui,
                tr(locale, "Max altitude (m)"),
                high,
                rules.altitude_max,
                (-1000.0, 10_000.0, 1.0),
                "scatter_altitude_max",
            ) {
                rules.altitude_max = value;
                changed = true;
            }
            if let Some(value) = field(
                ui,
                tr(locale, "Max scale %"),
                big,
                rules.scale_max as f32,
                (0.0, 1000.0, 5.0),
                "scatter_scale_max",
            ) {
                rules.scale_max = value.round() as u32;
                changed = true;
            }
        });

        ui.horizontal(|ui| {
            let hint = tr(
                locale,
                "Blends the base of the model into the terrain under it",
            );
            blend_changed |= widgets::check_value(
                ui,
                &mut rules.blend_ground,
                tr(locale, "Blend with ground"),
                hint,
            )
            .changed();
            if rules.blend_ground {
                widgets::caption(ui, tr(locale, "Blend height (m)"));
                if let Some(value) = widgets::number_input_stepper(
                    ui,
                    BLEND_HEIGHT_WIDTH,
                    blend,
                    rules.blend_height,
                    0.05,
                    MAX_BLEND_HEIGHT,
                    0.05,
                    "scatter_blend_height",
                ) {
                    rules.blend_height = value;
                    blend_changed = true;
                }
            }
        });
        if blend_changed {
            changed = true;
            ground_blend = worldgen::ground_blend_command(biome, &entry.model_id, rules);
        }
        ui.horizontal(|ui| {
            let toggled = widgets::switch_value(ui, &mut rules.collision, "");
            if toggled {
                changed = true;
                collision_command = worldgen::collision_command(biome, &model_id, rules.collision);
            }
            widgets::body_text(ui, tr(locale, "With collision"));
        });
        ui.horizontal(|ui| {
            changed |= widgets::switch_value(ui, &mut rules.random_rotation, "");
            widgets::body_text(ui, tr(locale, "Random rotation"));
        });
        ui.horizontal(|ui| {
            changed |= widgets::switch_value(ui, &mut rules.cluster_enabled, "");
            widgets::body_text(ui, tr(locale, "Clusters"));
        });
        if rules.cluster_enabled {
            ui.add_space(8.0);
            if let Some(value) = field(
                ui,
                tr(locale, "Cluster size"),
                cluster,
                rules.cluster_size as f32,
                (2.0, 1000.0, 1.0),
                "scatter_cluster_size",
            ) {
                rules.cluster_size = value.round() as u32;
                changed = true;
            }
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = widgets::modal_button(
                    ui,
                    icons::CHECK,
                    tr(locale, "Done"),
                    ModalButtonStyle::Primary,
                    DONE_WIDTH,
                    true,
                );
            });
        });
    });

    app.worldgen.commands.extend(ground_blend);
    app.worldgen.commands.extend(collision_command);
    if changed {
        if !reset_defaults
            && let Some(entry) =
                app.worldgen.panel.biome_scatter_entries[biome].get_mut(entry_index)
        {
            entry.customized = true;
        }
        sync_biome_scatter_to_project(app);
    }
    if done {
        app.worldgen.scatter_editor = None;
    }
}
