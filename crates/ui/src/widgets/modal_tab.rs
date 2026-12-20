//! Pestañas de modal estilo nav-tabs.

use egui::{FontId, Stroke};

/// Pestaña con aspecto de `.nav-tabs` de Bootstrap (texto + borde inferior).
pub fn modal_tab(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    modal_tab_sized(ui, label, active, 110.0)
}

/// Igual que [`modal_tab`] con un ancho concreto; las modales con muchas
/// pestañas las reparten para que quepan en una sola fila.
pub fn modal_tab_sized(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> bool {
    modal_tab_impl(ui, None, label, active, width)
}

/// Igual que [`modal_tab_sized`] con un icono delante del texto.
pub fn modal_tab_icon_sized(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    active: bool,
    width: f32,
) -> bool {
    modal_tab_impl(ui, Some(icon), label, active, width)
}

fn modal_tab_impl(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    label: &str,
    active: bool,
    width: f32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
    let painter = ui.painter();
    let text = match icon {
        Some(icon) => format!("{icon} {label}"),
        None => label.to_owned(),
    };
    painter.text(
        rect.center() - egui::vec2(0.0, 2.0),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        if active {
            crate::theme::TEXT
        } else {
            crate::theme::TEXT_MUTED
        },
    );
    painter.line_segment(
        [
            egui::pos2(rect.min.x, rect.max.y - 1.0),
            egui::pos2(rect.max.x, rect.max.y - 1.0),
        ],
        Stroke::new(
            if active { 2.0 } else { 1.0 },
            if active {
                crate::theme::INFO
            } else {
                crate::theme::BORDER
            },
        ),
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
