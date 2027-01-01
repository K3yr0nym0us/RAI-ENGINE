//! Built-in sounds listed with the project sounds, and the footstep mix.

use rai_engine_core::built_in_sounds::{BuiltInSound, BuiltInSoundCategory};
use rai_engine_core::footsteps::FootstepSettings;

use crate::editor::ui::accordion;

use super::*;

pub(crate) fn built_in_name(sound: BuiltInSound, locale: Locale) -> &'static str {
    crate::editor::i18n::tr(locale, sound.name_key())
}

fn category_icon(category: BuiltInSoundCategory) -> &'static str {
    match category {
        BuiltInSoundCategory::Menu => icons::MUSIC_NOTES,
        BuiltInSoundCategory::Weapons => icons::CROSSHAIR,
        BuiltInSoundCategory::Footsteps => icons::FOOTPRINTS,
    }
}

/// Built-in sounds grouped in one sub-accordion per logical category.
pub(super) fn built_in_rows(
    ui: &mut egui::Ui,
    locale: Locale,
    open_category: &mut Option<&'static str>,
    actions: &mut Vec<LeftAction>,
) {
    for &category in BuiltInSoundCategory::ALL {
        let is_open = *open_category == Some(category.id());
        let title = crate::editor::i18n::tr(locale, category.title_key());
        let response = accordion::item(
            ui,
            egui::Id::new(("editor_acc_sound_category", category.id())),
            2,
            is_open,
            |ui, openness| {
                accordion::header(ui, category_icon(category), title, is_open, openness, 2)
            },
            |ui| {
                for sound in category.sounds() {
                    built_in_row(ui, sound, locale, actions);
                }
            },
        );
        if response.clicked() {
            *open_category = if is_open { None } else { Some(category.id()) };
        }
        ui.add_space(2.0);
    }
}

/// One row per built-in sound: it can be heard but not removed.
fn built_in_row(
    ui: &mut egui::Ui,
    sound: BuiltInSound,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(4)
        .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::body_text_truncated(ui, built_in_name(sound, locale))
                    .on_hover_text(sound.id());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_action(
                        ui,
                        icons::COPY,
                        18.0,
                        crate::editor::theme::TEXT_MUTED,
                        crate::editor::i18n::tr(locale, "Copy id"),
                    ) {
                        ui.ctx().copy_text(sound.id().to_string());
                    }
                    if widgets::icon_action(
                        ui,
                        icons::PLAY,
                        18.0,
                        crate::editor::theme::INFO,
                        crate::editor::i18n::tr(locale, "Play sound"),
                    ) {
                        actions.push(LeftAction::PreviewBuiltinSound(sound.id()));
                    }
                    widgets::tiny(ui, crate::editor::i18n::tr(locale, "Built-in"));
                });
            });
        });
    ui.add_space(4.0);
}

/// Footstep controls inside the Sounds accordion: master gain, pitch spread,
/// stride, hearing distance and run/crouch intensity.
pub(super) fn footstep_controls(
    ui: &mut egui::Ui,
    locale: Locale,
    settings: &FootstepSettings,
    actions: &mut Vec<LeftAction>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::same(8))
        .corner_radius(6)
        .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
        .show(ui, |ui| {
            widgets::body_text(ui, crate::editor::i18n::tr(locale, "Footsteps"));
            ui.add_space(4.0);
            let globals: [(&str, &str, f32, f32, f32, f32); 6] = [
                (
                    "Master volume",
                    FootstepSettings::MASTER_VOLUME,
                    settings.master_volume,
                    0.0,
                    2.0,
                    0.05,
                ),
                (
                    "Pitch variation",
                    FootstepSettings::PITCH_VARIATION,
                    settings.pitch_variation,
                    0.0,
                    0.5,
                    0.01,
                ),
                (
                    "Step stride",
                    FootstepSettings::STRIDE,
                    settings.stride,
                    0.3,
                    2.0,
                    0.05,
                ),
                (
                    "Max hearing distance",
                    FootstepSettings::MAX_DISTANCE,
                    settings.max_distance,
                    2.0,
                    100.0,
                    1.0,
                ),
                (
                    "Run intensity",
                    FootstepSettings::RUN_INTENSITY,
                    settings.run_intensity,
                    0.5,
                    2.0,
                    0.05,
                ),
                (
                    "Crouch intensity",
                    FootstepSettings::CROUCH_INTENSITY,
                    settings.crouch_intensity,
                    0.0,
                    1.5,
                    0.05,
                ),
            ];
            for (label, key, value, min, max, step) in globals {
                widgets::caption(ui, crate::editor::i18n::tr(locale, label));
                ui.add_space(4.0);
                let mut current = value;
                if widgets::range_slider(
                    ui,
                    &mut current,
                    min,
                    max,
                    step,
                    crate::editor::theme::CONTROL_BLUE,
                ) {
                    actions.push(LeftAction::SetFootstepSetting {
                        key: key.to_string(),
                        value: current,
                    });
                }
                ui.add_space(8.0);
            }
        });
}
