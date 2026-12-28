use crate::editor::cli::Locale;
use crate::editor::hud_editor::{HudElement, HudElementKind};
use crate::editor::i18n::tr;

/// Etiqueta localizada del elemento para el título de su ventana nativa de
/// configuración (badge de tipo + nombre/clave, sin viñeta de acordeón).
pub(crate) fn element_mini_title(element: &HudElement, locale: Locale) -> String {
    let label = element_label(element, locale);
    let badge = element_badge(element, locale);
    if badge.is_empty() {
        label
    } else {
        format!("{badge} · {label}")
    }
}

pub(super) fn element_label(element: &HudElement, locale: Locale) -> String {
    let header = if !element.user_label.trim().is_empty() {
        element.user_label.clone()
    } else {
        match element.kind {
            HudElementKind::TextInput
            | HudElementKind::Range
            | HudElementKind::Select
            | HudElementKind::Radio
            | HudElementKind::LifeBar => element.label.clone(),
            _ => element
                .text_value
                .as_ref()
                .map_or(element.label.as_str(), |text| text.source_text())
                .to_string(),
        }
    };
    if header.trim().is_empty() {
        match element.kind {
            HudElementKind::Text => tr(locale, "Empty text").to_string(),
            HudElementKind::Button => tr(locale, "Button").to_string(),
            HudElementKind::Image => tr(locale, "Empty image").to_string(),
            HudElementKind::Object => format!("{} #{}", tr(locale, "Object"), element.id),
            HudElementKind::TextInput => tr(locale, "Text input").to_string(),
            HudElementKind::Range => tr(locale, "Range").to_string(),
            HudElementKind::Select => tr(locale, "Select").to_string(),
            HudElementKind::Radio => tr(locale, "Radios").to_string(),
            HudElementKind::LifeBar => tr(locale, "Life bar").to_string(),
        }
    } else {
        header
    }
}

fn element_badge(element: &HudElement, locale: Locale) -> String {
    match element.kind {
        HudElementKind::TextInput => tr(locale, "Text input").to_string(),
        HudElementKind::Range => tr(locale, "Range").to_string(),
        HudElementKind::Select => tr(locale, "Select").to_string(),
        HudElementKind::Radio => tr(locale, "Radios").to_string(),
        HudElementKind::LifeBar => tr(locale, "Life bar").to_string(),
        _ => String::new(),
    }
}
