//! "Distribute across the world" panel: one accordion per biome listing its
//! models. Each model is edited in its own window (`scatter_editor`).

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::worldgen;

use super::super::{accordion, widgets};
use super::common::{SIDE_PANEL_MIN_HEIGHT, fieldset};
use super::scatter_editor::model_label;
use super::textures::{biome_texture_name, sync_biome_scatter_to_project};

/// Room the collision switch, blend check, pencil and trash take from the model name.
const ROW_ACTIONS_WIDTH: f32 = 104.0;

/// Adds an entry with the first model the biome does not use yet and returns
/// its index.
fn add_entry(app: &mut EditorApp, biome: usize, options: &[String]) -> usize {
    let size = app.worldgen.panel.size;
    let entries = &mut app.worldgen.panel.biome_scatter_entries[biome];
    let model_id = options
        .iter()
        .find(|candidate| {
            let candidate = candidate.as_str();
            !entries.iter().any(|entry| entry.model_id == candidate)
        })
        .unwrap_or(&options[0])
        .clone();
    // Ids feed the blueprint ids: unique even after removing entries.
    let next = (0..)
        .find(|n| {
            let id = format!("wg-biome-{biome}-{n}");
            !entries.iter().any(|entry| entry.id == id)
        })
        .unwrap_or(entries.len());
    entries.push(worldgen::BiomeScatterEntry {
        id: format!("wg-biome-{biome}-{next}"),
        model_id: model_id.clone(),
        rules: worldgen::model_scatter_rules_at_size(&model_id, biome, size),
        customized: false,
    });
    entries.len() - 1
}

fn biome_body(ui: &mut egui::Ui, app: &mut EditorApp, biome: usize) {
    let locale = app.cli.locale;
    let options = worldgen::worldgen_model_ids_for_biome(biome, &app.assets);
    if options.is_empty() {
        widgets::note(
            ui,
            tr(locale, "No environment models available for this biome"),
        );
        return;
    }

    let width = ui.available_width();
    if widgets::wide_button_click_sized(
        ui,
        width,
        icons::PLUS,
        tr(locale, "Add model"),
        tr(locale, "Add an environment model to this biome"),
        theme::SUCCESS,
    ) {
        let index = add_entry(app, biome, &options);
        app.worldgen.edit_scatter(biome, index);
        sync_biome_scatter_to_project(app);
    }
    ui.add_space(2.0);

    let mut edit = None;
    let mut remove = None;
    let mut commands = Vec::new();
    for (index, entry) in app.worldgen.panel.biome_scatter_entries[biome]
        .iter_mut()
        .enumerate()
    {
        let name = model_label(locale, &entry.model_id, &app.assets.models);
        widgets::list_row(ui, &name, ROW_ACTIONS_WIDTH, |ui| {
            if widgets::icon_action(
                ui,
                icons::TRASH,
                18.0,
                theme::DANGER,
                tr(locale, "Remove model"),
            ) {
                remove = Some(index);
            }
            if widgets::icon_action(
                ui,
                icons::PENCIL,
                18.0,
                theme::WARNING,
                tr(locale, "Edit model"),
            ) {
                edit = Some(index);
            }
            if widgets::check_value(
                ui,
                &mut entry.rules.blend_ground,
                "",
                tr(locale, "Blend with ground"),
            )
            .changed()
            {
                entry.customized = true;
                if let Some(command) =
                    worldgen::ground_blend_command(biome, &entry.model_id, &entry.rules)
                {
                    commands.push(command);
                }
            }
            if widgets::switch_value(ui, &mut entry.rules.collision, tr(locale, "With collision")) {
                entry.customized = true;
                if let Some(command) =
                    worldgen::collision_command(biome, &entry.model_id, entry.rules.collision)
                {
                    commands.push(command);
                }
            }
        });
    }
    if !commands.is_empty() {
        app.worldgen.commands.extend(commands);
        sync_biome_scatter_to_project(app);
    }
    if let Some(index) = edit {
        app.worldgen.edit_scatter(biome, index);
    }
    if let Some(index) = remove {
        app.worldgen.scatter_remove_confirm = Some((biome, index));
    }
}

pub(super) fn distribute_blueprints(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    fieldset(
        ui,
        tr(locale, "Distribute across the world"),
        false,
        SIDE_PANEL_MIN_HEIGHT,
        |ui| {
            let active: Vec<usize> = (0..4)
                .filter(|index| app.worldgen.panel.biomes[*index])
                .collect();
            if active.is_empty() {
                widgets::note(
                    ui,
                    tr(locale, "Enable a biome to distribute environment models"),
                );
                return;
            }
            if app.worldgen.library_path.is_none() {
                widgets::note(ui, tr(locale, "Worldgen plugin not installed"));
                ui.add_space(6.0);
            }

            egui::ScrollArea::vertical()
                .id_salt("worldgen_scatter_biomes_scroll")
                .max_height(460.0)
                .show(ui, |ui| {
                    for biome in active {
                        let open = app.worldgen.open_scatter_biome == Some(biome);
                        let header = format!(
                            "{} ({})",
                            biome_texture_name(biome, locale),
                            app.worldgen.panel.biome_scatter_entries[biome].len()
                        );
                        let response = accordion::item(
                            ui,
                            egui::Id::new(("worldgen_scatter_biome", biome)),
                            0,
                            open,
                            |ui, openness| {
                                accordion::header(ui, icons::CUBE, &header, open, openness, 0)
                            },
                            |ui| biome_body(ui, app, biome),
                        );
                        if response.clicked() {
                            app.worldgen.open_scatter_biome = if open { None } else { Some(biome) };
                        }
                        ui.add_space(4.0);
                    }
                });
        },
    );
}
