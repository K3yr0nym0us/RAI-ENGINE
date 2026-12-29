//! Controles de alternancia: switch, checkbox, toggle de icono y pastillas.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};

/// Switch de Bootstrap interactivo (32×18). Devuelve `true` si cambió.
pub fn switch_value(ui: &mut egui::Ui, value: &mut bool, hint: &str) -> bool {
    switch_value_sized(ui, value, 32.0, 18.0, hint)
}

/// Switch de Bootstrap con tamaño explícito (`width`×`height`). Devuelve
/// `true` si cambió.
pub fn switch_value_sized(
    ui: &mut egui::Ui,
    value: &mut bool,
    width: f32,
    height: f32,
    hint: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let mut changed = false;
    if enabled && response.clicked() {
        *value = !*value;
        changed = true;
    }

    let alpha = if enabled { 1.0 } else { 0.55 };
    let painter = ui.painter();
    let fill = if *value {
        crate::theme::CONTROL_BLUE
    } else {
        crate::theme::SWITCH_OFF
    };
    painter.rect_filled(
        rect,
        egui::CornerRadius::same((height * 0.5) as u8),
        fill.linear_multiply(alpha),
    );

    let knob = (height * 0.5 - 2.0).max(1.0);
    let cx = if *value {
        rect.right() - height * 0.5
    } else {
        rect.left() + height * 0.5
    };
    painter.circle_filled(
        egui::pos2(cx, rect.center().y),
        knob,
        Color32::WHITE.linear_multiply(alpha),
    );

    // Sin tooltip para los controles habilitados: solo se usa para explicar
    // por qué un control deshabilitado no se puede pulsar.
    if !hint.is_empty() {
        let _ = response.on_hover_text(hint);
    }
    changed
}

/// Checkbox cuadrado estilo Bootstrap (`.form-check-input`): caja redondeada
/// con borde, relleno azul y check blanco al marcarse. Devuelve la respuesta
/// del control; `changed()` indica si se alternó.
pub fn check_value(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: impl Into<egui::WidgetText>,
    hint: &str,
) -> egui::Response {
    check_value_hints(ui, value, label, hint, hint)
}

/// Como [`check_value`], pero permite tooltips distintos para la caja
/// (`box_hint`, p. ej. la acción de marcar/desmarcar) y para el texto
/// (`label_hint`, p. ej. el valor completo). El tooltip del texto se limita
/// en ancho para que rutas largas se envuelvan.
pub fn check_value_hints(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: impl Into<egui::WidgetText>,
    box_hint: &str,
    label_hint: &str,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let galley = label.into().into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    const BOX: f32 = 16.0;
    const GAP: f32 = 6.0;
    let height = BOX.max(galley.size().y);
    let (rect, mut response) =
        ui.allocate_exact_size(egui::vec2(BOX + GAP + galley.size().x, height), sense);
    if enabled {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            *value = !*value;
            response.mark_changed();
        }
    }

    let alpha = if enabled { 1.0 } else { 0.55 };
    let hover = enabled && response.hovered();
    let box_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - BOX * 0.5),
        egui::vec2(BOX, BOX),
    );
    let fill = if *value {
        crate::theme::CONTROL_BLUE
    } else {
        crate::theme::INPUT_BG
    };
    let border = if *value {
        crate::theme::CONTROL_BLUE
    } else if hover {
        crate::theme::TEXT_MUTED
    } else {
        crate::theme::BORDER
    };
    let painter = ui.painter().clone();
    painter.rect_filled(
        box_rect,
        egui::CornerRadius::same(4),
        fill.linear_multiply(alpha),
    );
    painter.rect_stroke(
        box_rect,
        egui::CornerRadius::same(4),
        Stroke::new(1.0, border.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    if *value {
        let point =
            |x: f32, y: f32| egui::pos2(box_rect.left() + BOX * x, box_rect.top() + BOX * y);
        painter.add(egui::Shape::line(
            vec![point(0.22, 0.55), point(0.42, 0.75), point(0.78, 0.30)],
            Stroke::new(2.0, Color32::WHITE.linear_multiply(alpha)),
        ));
    }
    painter.galley(
        egui::pos2(
            box_rect.right() + GAP,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        crate::theme::TEXT_MUTED,
    );

    let hover_pos = ui.ctx().pointer_hover_pos();
    let box_hovered = hover && hover_pos.is_some_and(|pos| box_rect.contains(pos));
    let hint = if box_hovered { box_hint } else { label_hint };
    if !hint.is_empty() && hover {
        response = response.on_hover_ui(|ui| {
            ui.set_max_width(320.0);
            ui.label(hint);
        });
    }
    response
}

/// Icono cuadrado interactivo. Devuelve `true` si se pulsó.
pub fn icon_toggle_value(ui: &mut egui::Ui, icon: &str, value: &mut bool, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let mut changed = false;
    if enabled && response.clicked() {
        *value = !*value;
        changed = true;
    }

    let (fill, stroke, color) = if *value {
        (
            crate::theme::INFO,
            crate::theme::INFO,
            crate::theme::WARNING_TEXT,
        )
    } else {
        (
            Color32::TRANSPARENT,
            crate::theme::OUTLINE_SECONDARY,
            crate::theme::OUTLINE_SECONDARY,
        )
    };
    let alpha = if enabled { 1.0 } else { 0.55 };

    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(14.0),
        color.linear_multiply(alpha),
    );

    let _ = response.on_hover_text(hint);
    changed
}

/// Pastilla interactiva. Devuelve `true` si se pulsó.
pub fn pill_button_click(ui: &mut egui::Ui, label: &str, active: bool, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let font = FontId::proportional(12.0);
    let text_color = if active {
        crate::theme::WARNING_TEXT
    } else {
        crate::theme::OUTLINE_SECONDARY
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_color);
    let width = galley.size().x + 16.0;

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let (fill, stroke) = if active {
        (crate::theme::INFO, crate::theme::INFO)
    } else {
        (Color32::TRANSPARENT, crate::theme::OUTLINE_SECONDARY)
    };
    let alpha = if enabled { 1.0 } else { 0.55 };

    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        text_color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Fila de pastillas interactiva: devuelve el índice pulsado.
pub fn tier_row_choice(ui: &mut egui::Ui, tiers: &[(&str, bool)], hint: &str) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (index, (label, active)) in tiers.iter().enumerate() {
            if pill_button_click(ui, label, *active, hint) {
                clicked = Some(index);
            }
        }
    });
    clicked
}
