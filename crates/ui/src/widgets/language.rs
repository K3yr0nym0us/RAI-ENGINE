//! Selector y botón compacto del idioma de la interfaz.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};

use super::button::SMALL_ICON_BUTTON_SIZE;

/// Selector compacto del idioma de la interfaz. Devuelve el idioma elegido.
/// Alto fijo de botón común (30 px, [`SMALL_ICON_BUTTON_SIZE`]): el `ComboBox`
/// de egui no acepta alto de botón (su `height()` es el del desplegable), así
/// que el alto extra va solo en `button_padding.y` dentro de un ámbito; la
/// fuente del texto y la lista desplegable no cambian. El `horizontal_top`
/// externo importa: el `horizontal` interno del `ComboBox` asume el alto de
/// interacción (18 px) y egui lo centra en la fila, lo que desplazaría el
/// combo `(30 − 18) / 2 = 6 px` hacia abajo frente a un botón de 30 px.
pub fn language_combo(
    ui: &mut egui::Ui,
    width: f32,
    selected: crate::i18n::Locale,
) -> Option<crate::i18n::Locale> {
    let mut next = selected;
    ui.scope(|ui| {
        let text_height = ui
            .painter()
            .layout_no_wrap(
                selected.native_name().to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                Color32::TRANSPARENT,
            )
            .size()
            .y;
        let content_height = text_height.max(ui.spacing().icon_width);
        let natural_height = content_height + 2.0 * ui.spacing().button_padding.y;
        if natural_height < SMALL_ICON_BUTTON_SIZE {
            ui.spacing_mut().button_padding.y += (SMALL_ICON_BUTTON_SIZE - natural_height) * 0.5;
        }
        ui.horizontal_top(|ui| {
            egui::ComboBox::from_id_salt("ui-language-combo")
                .width(width)
                .selected_text(selected.native_name())
                .show_ui(ui, |ui| {
                    for locale in crate::i18n::Locale::all() {
                        ui.selectable_value(&mut next, locale, locale.native_name());
                    }
                });
        });
    });
    (next != selected).then_some(next)
}

/// Botón compacto del idioma (muestra el idioma al que se cambiaría).
pub fn language_button(ui: &mut egui::Ui, width: f32, label: &str, tooltip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

    let hovered = response.hovered();
    let fill = Color32::from_rgb(0x0f, 0x11, 0x20);
    let border = if hovered {
        Color32::from_rgb(0x47, 0x55, 0x69)
    } else {
        crate::theme::BORDER
    };
    let text_color = if hovered {
        Color32::from_rgb(0xcb, 0xd5, 0xe1)
    } else {
        Color32::from_rgb(0x94, 0xa3, 0xb8)
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        text_color,
    );

    let response = response.on_hover_text(tooltip);
    response.clicked()
}
