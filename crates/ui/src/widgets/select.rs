//! Placeholder de select y selects indexados de una línea.

use egui::{Align2, FontId, Sense, Stroke, StrokeKind};
use egui_phosphor::regular as icons;

pub fn select_placeholder(ui: &mut egui::Ui, value: &str, hint: &str) {
    select_placeholder_sized(ui, ui.available_width(), value, hint);
}

pub fn select_placeholder_sized(ui: &mut egui::Ui, width: f32, value: &str, hint: &str) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::hover());

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        crate::theme::PANEL_BG,
        Stroke::new(1.0, crate::theme::BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        rect.left_center() + egui::vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        value,
        FontId::proportional(13.0),
        crate::theme::TEXT,
    );
    painter.text(
        rect.right_center() - egui::vec2(8.0, 0.0),
        Align2::RIGHT_CENTER,
        icons::CARET_DOWN,
        FontId::proportional(13.0),
        crate::theme::TEXT_MUTED,
    );

    response.on_hover_text(hint);
}

/// Select de una lista corta ya traducida: muestra el valor actual
/// (`options[*selected]`) y devuelve `true` si la selección cambió.
/// `selected` fuera de rango se corrige a 0; sin opciones no pinta nada.
pub fn select_index(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[String],
    selected: &mut usize,
) -> bool {
    select_index_impl(ui, id, width, options, selected, false)
}

/// Como [`select_index`], pero el texto seleccionado se muestra en una sola
/// línea truncada al ancho del select (`ComboBox::truncate`): nunca envuelve
/// ni crece el alto de la fila. Para selects en filas densas de ancho fijo.
pub fn select_index_truncated(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[String],
    selected: &mut usize,
) -> bool {
    select_index_impl(ui, id, width, options, selected, true)
}

fn select_index_impl(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[String],
    selected: &mut usize,
    truncate: bool,
) -> bool {
    if options.is_empty() {
        return false;
    }
    if *selected >= options.len() {
        *selected = 0;
    }
    let mut combo = egui::ComboBox::from_id_salt(id).width(width);
    if truncate {
        combo = combo.truncate();
    }
    let mut changed = false;
    combo
        .selected_text(options[*selected].clone())
        .show_ui(ui, |ui| {
            for (index, label) in options.iter().enumerate() {
                if ui.selectable_label(index == *selected, label).clicked() {
                    *selected = index;
                    changed = true;
                }
            }
        });
    changed
}
