//! Native window with the footstep sound of one biome or surface.

use egui_phosphor::regular as icons;
use rai_engine_core::built_in_sounds::BuiltInSound;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetEntry;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;

use super::super::widgets::{self, ModalButtonStyle};
use super::textures::{MUD_SLOT, biome_texture_name};

/// Width of the footer button.
const CLOSE_WIDTH: f32 = 110.0;

/// Window title: what is edited plus the biome or surface name.
pub(crate) fn footstep_editor_title(app: &EditorApp) -> String {
    let locale = app.cli.locale;
    let name = app
        .worldgen
        .footstep_editor
        .map(|slot| biome_texture_name(slot, locale))
        .unwrap_or_default();
    format!("{}: {name}", tr(locale, "Footsteps"))
}

fn footstep_sound_options(locale: Locale, sounds: &[AssetEntry]) -> Vec<(String, String)> {
    let built_in = tr(locale, "Built-in");
    let mut options = vec![(String::new(), tr(locale, "Default sound").to_string())];
    for sound in BuiltInSound::ALL {
        if sound.id().starts_with("footstep_") {
            options.push((
                sound.id().to_string(),
                format!("{} ({built_in})", tr(locale, sound.name_key())),
            ));
        }
    }
    options.extend(
        sounds
            .iter()
            .filter_map(|sound| Some((sound.id.clone()?, sound.name.clone()))),
    );
    options
}

fn preview_footstep_sound(app: &mut EditorApp, sound: &str) {
    if sound.is_empty() {
        return;
    }
    if BuiltInSound::from_id(sound).is_some() {
        app.send_engine(json!({ "cmd": "preview_builtin_sound", "sound": sound }));
        return;
    }
    if let Some(path) = app
        .assets
        .sounds
        .iter()
        .find(|entry| entry.id.as_deref() == Some(sound))
        .map(|entry| entry.path.clone())
    {
        app.send_engine(json!({ "cmd": "play_audio", "path": path, "loop_": false }));
    }
}

fn set_footstep_sound(app: &mut EditorApp, slot: usize, sound: String) {
    if slot == MUD_SLOT {
        app.worldgen.panel.mud_footstep_sound = sound.clone();
        app.project_state.worldgen_mud_footstep = Some(sound.clone());
        app.worldgen.biome_textures_synced = true;
        if app.cli.context.is_3d() {
            app.send_engine(json!({ "cmd": "set_mud_footstep", "sound": sound }));
        }
        return;
    }
    let Some(current) = app.worldgen.panel.biome_footstep_sounds.get_mut(slot) else {
        return;
    };
    *current = sound;
    let sounds = app.worldgen.panel.biome_footstep_sounds.clone();
    app.project_state.worldgen_biome_footsteps = Some(sounds.clone());
    app.worldgen.biome_textures_synced = true;
    if app.cli.context.is_3d() {
        app.send_engine(json!({ "cmd": "set_biome_footsteps", "sounds": sounds }));
    }
}

/// Body of the window. A chosen sound applies at once.
pub(crate) fn show_footstep_editor(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(slot) = app.worldgen.footstep_editor else {
        return;
    };
    let panel = &app.worldgen.panel;
    let current = if slot == MUD_SLOT {
        panel.mud_footstep_sound.clone()
    } else {
        panel
            .biome_footstep_sounds
            .get(slot)
            .cloned()
            .unwrap_or_default()
    };
    let mut options = footstep_sound_options(locale, &app.assets.sounds);
    if !current.is_empty() && !options.iter().any(|(value, _)| *value == current) {
        options.push((current.clone(), current.clone()));
    }
    let mut selected = Some(current.clone());
    let mut changed = false;
    let mut play = false;
    let mut close = false;

    widgets::modal_panel(ui, |ui| {
        widgets::caption(ui, tr(locale, "Footsteps"));
        ui.add_space(4.0);
        widgets::top_row(ui, |ui| {
            let width = (ui.available_width()
                - widgets::SMALL_ICON_BUTTON_SIZE
                - ui.spacing().item_spacing.x)
                .max(0.0);
            // The combo truncates against the free width, not its own: it only
            // gets its own.
            ui.allocate_ui_with_layout(
                egui::vec2(width, widgets::SMALL_ICON_BUTTON_SIZE),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_max_width(width);
                    changed = widgets::combo_string_truncated(
                        ui,
                        "worldgen_footstep_editor",
                        width,
                        &options,
                        &mut selected,
                    );
                },
            );
            play = widgets::small_icon_button_click(ui, icons::PLAY, tr(locale, "Play sound"));
        });
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = widgets::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Close"),
                    ModalButtonStyle::Secondary,
                    CLOSE_WIDTH,
                    true,
                );
            });
        });
    });

    if play {
        preview_footstep_sound(app, &current);
    }
    if changed
        && let Some(sound) = selected
        && sound != current
    {
        set_footstep_sound(app, slot, sound);
    }
    if close {
        app.worldgen.footstep_editor = None;
    }
}
