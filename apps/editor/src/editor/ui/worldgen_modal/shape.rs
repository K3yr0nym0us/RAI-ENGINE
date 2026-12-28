//! Shape options of the generator: captioned tier rows side by side.

use crate::editor::cli::Locale;
use crate::editor::ui::components as ui_kit;
use crate::editor::worldgen::PanelState;

use super::common::t;

/// Space between two option groups of the row.
const FIELD_GAP: f32 = 24.0;
/// Relief strengths offered, with their labels.
const RELIEF: [(&str, f32); 3] = [("Off", 0.0), ("Normal", 1.0), ("Strong", 1.6)];

/// Erosion strengths offered, with their labels.
const EROSION: [(&str, f32); 3] = [("Off", 0.0), ("Normal", 1.0), ("Strong", 1.8)];
/// Ground cover densities offered, with their labels.
const COVER: [(&str, f32); 3] = [("Off", 0.0), ("Normal", 1.0), ("Dense", 1.7)];

pub(super) fn shape_options(ui: &mut egui::Ui, panel: &mut PanelState, locale: Locale) {
    ui_kit::top_row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = FIELD_GAP;
        ui.vertical(|ui| tier_field(ui, locale, "Erosion", &EROSION, &mut panel.erosion));
        ui.vertical(|ui| tier_field(ui, locale, "Ground relief", &RELIEF, &mut panel.relief));
        ui.vertical(|ui| tier_field(ui, locale, "Grass and pebbles", &COVER, &mut panel.cover));
    });
}

/// Caption above its choices.
fn tier_field<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    locale: Locale,
    caption: &'static str,
    tiers: &[(&'static str, T)],
    value: &mut T,
) {
    ui_kit::caption(ui, &t(locale, caption));
    ui.add_space(4.0);
    let labels: Vec<String> = tiers.iter().map(|(label, _)| t(locale, label)).collect();
    let choices: Vec<(&str, bool)> = labels
        .iter()
        .zip(tiers)
        .map(|(label, (_, tier))| (label.as_str(), tier == value))
        .collect();
    if let Some(index) = ui_kit::tier_row_choice(ui, &choices, "") {
        *value = tiers[index].1;
    }
}
