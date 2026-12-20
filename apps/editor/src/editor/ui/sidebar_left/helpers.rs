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

/// Número de casilla de una clave `belt_N` de plantilla (`1..=9`).
pub(super) fn belt_slot_number(key: &str) -> Option<u32> {
    let max = rai_engine_core::player_ui::BELT_SLOT_COUNT as u32;
    key.strip_prefix("belt_")
        .and_then(|suffix| suffix.parse::<u32>().ok())
        .filter(|number| (1..=max).contains(number))
}

/// Casillas del cinturón presentes en la lista, por número ascendente:
/// `(número, id del botón)`.
pub(super) fn belt_slots(items: &[crate::editor::hud_editor::HudElement]) -> Vec<(u32, u32)> {
    let mut slots: Vec<(u32, u32)> = items
        .iter()
        .filter(|element| element.kind == crate::editor::hud_editor::HudElementKind::Button)
        .filter_map(|element| belt_slot_number(&element.key).map(|n| (n, element.id)))
        .collect();
    slots.sort_by_key(|(number, _)| *number);
    slots
}

/// Id de la primera casilla del cinturón (la menor `belt_N` presente).
pub(super) fn belt_first_slot_id(items: &[crate::editor::hud_editor::HudElement]) -> Option<u32> {
    belt_slots(items).first().map(|(_, id)| *id)
}

/// Elementos del cinturón a borrar, por casilla ascendente: el botón y su
/// texto-número asociado. La plantilla (`belt_hud_elements`) asigna ids
/// entrelazados —botón `belt_N` y su texto `N` en el id siguiente— y el
/// guardado conserva esos ids, así que el texto asociado es el `Text` con
/// `id == botón + 1` cuyo literal es `N` (un texto «1» ajeno no se toca).
pub(super) fn belt_removal_ids(
    items: &[crate::editor::hud_editor::HudElement],
) -> Vec<(crate::editor::hud_editor::HudElementKind, u32)> {
    use crate::editor::hud_editor::HudElementKind;
    let mut removals = Vec::new();
    for (number, button_id) in belt_slots(items) {
        removals.push((HudElementKind::Button, button_id));
        if let Some(text) = items.iter().find(|element| {
            element.kind == HudElementKind::Text
                && element.id == button_id.saturating_add(1)
                && element.label == number.to_string()
        }) {
            removals.push((HudElementKind::Text, text.id));
        }
    }
    removals
}

/// Estado derivado del grupo Belt (sin struct persistido): activado cuando
/// TODAS las casillas `belt_*` están visibles y sus textos-número asociados
/// tienen alfa > 0. Mixto ⇒ apagado.
pub(super) fn belt_group_active(items: &[crate::editor::hud_editor::HudElement]) -> bool {
    use crate::editor::hud_editor::HudElementKind;
    let slots = belt_slots(items);
    if slots.is_empty() {
        return false;
    }
    slots.iter().all(|(number, button_id)| {
        let button_visible = items
            .iter()
            .find(|e| e.kind == HudElementKind::Button && e.id == *button_id)
            .map(|e| e.visible)
            .unwrap_or(false);
        let text_visible = items
            .iter()
            .find(|e| {
                e.kind == HudElementKind::Text
                    && e.id == button_id.saturating_add(1)
                    && e.label == number.to_string()
            })
            .map(|e| e.text_color.map(|c| c[3] > 0.0).unwrap_or(true))
            .unwrap_or(true);
        button_visible && text_visible
    })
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
