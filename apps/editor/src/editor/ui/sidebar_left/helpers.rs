use egui::Color32;
use egui_phosphor::regular as icons;

use crate::editor::cli::Locale;
use crate::editor::ui::{accordion, widgets};

use super::actions::LeftAction;
use super::state::{Section, SidebarLeftState};

pub(super) fn section(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    section: Section,
    icon: &str,
    title: &str,
    enabled: bool,
    body: impl FnOnce(&mut egui::Ui, &mut SidebarLeftState),
) {
    let is_open = state.open_section == Some(section);
    let response = accordion::item(
        ui,
        egui::Id::new(("editor_acc_section", section.id())),
        0,
        is_open,
        |ui, openness| accordion::header(ui, icon, title, is_open, openness, 0),
        |ui| {
            ui.add_enabled_ui(enabled, |ui| body(ui, state));
        },
    );

    if response.clicked() {
        state.toggle_section(section);
    }

    ui.add_space(2.0);
}

pub(super) fn sub(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    id: &'static str,
    icon: &str,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    sub_at(ui, &mut state.open_sub, id, icon, title, body);
}

pub(super) fn sub_at(
    ui: &mut egui::Ui,
    open: &mut Option<&'static str>,
    id: &'static str,
    icon: &str,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    let is_open = *open == Some(id);
    let response = accordion::item(
        ui,
        egui::Id::new(("editor_acc_sub", id)),
        1,
        is_open,
        |ui, openness| accordion::header(ui, icon, title, is_open, openness, 1),
        body,
    );

    if response.clicked() {
        *open = if is_open { None } else { Some(id) };
    }

    ui.add_space(2.0);
}

/// Nombre de pantalla único para una plantilla: `base` o `base 2`, `base 3`…
pub(super) fn unique_ui_screen_name(
    screens: &[crate::editor::ui_screens::UiScreenEntry],
    base: &str,
) -> String {
    if !screens.iter().any(|screen| screen.name == base) {
        return base.to_string();
    }
    let mut suffix = 2;
    loop {
        let name = format!("{base} {suffix}");
        if !screens.iter().any(|screen| screen.name == name) {
            return name;
        }
        suffix += 1;
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn footer(
    ui: &mut egui::Ui,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) -> Option<Locale> {
    // Una sola fila: Plugins ocupa el ancho restante y el combo conserva el
    // suyo (120 px); el hueco entre ambos es el `item_spacing` del tema.
    let language_width = 120.0;
    let gap = ui.spacing().item_spacing.x;
    let plugins_width = (ui.available_width() - language_width - gap).max(0.0);

    let mut next = None;
    ui.horizontal(|ui| {
        if widgets::wide_button_solid_bold_sized(
            ui,
            plugins_width,
            icons::PUZZLE_PIECE,
            crate::editor::i18n::tr(locale, "Plugins"),
            crate::editor::i18n::tr(locale, "Open the plugins catalog"),
            crate::editor::theme::ACCENT,
            Color32::WHITE,
        ) {
            actions.push(LeftAction::OpenPlugins);
        }

        next = widgets::language_combo(ui, language_width, locale);
    });

    next
}
