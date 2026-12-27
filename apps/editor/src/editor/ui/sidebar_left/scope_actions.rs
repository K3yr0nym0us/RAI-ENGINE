//! Globe and copy buttons shared by the rows of the User Interface accordion.

use super::*;
use crate::editor::ui_scope::UiTarget;

/// Width the two buttons take in a row.
pub(super) const WIDTH: f32 = 52.0;

/// Draws the globe: share a local element, or keep a global one in this scene.
pub(super) fn globe(
    ui: &mut egui::Ui,
    target: UiTarget,
    name: &str,
    global: bool,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    let (icon, color, hint) = if global {
        (icons::GLOBE_X, crate::editor::theme::WARNING, "Make local")
    } else {
        (icons::GLOBE, crate::editor::theme::ACCENT, "Globalize")
    };
    if widgets::icon_action(ui, icon, 18.0, color, crate::editor::i18n::tr(locale, hint)) {
        actions.push(LeftAction::SetUiScope {
            target,
            name: name.to_string(),
            global: !global,
        });
    }
}

pub(super) fn duplicate(ui: &mut egui::Ui, locale: Locale) -> bool {
    widgets::icon_action(
        ui,
        icons::COPY,
        18.0,
        crate::editor::theme::TEXT_MUTED,
        crate::editor::i18n::tr(locale, "Duplicate"),
    )
}
