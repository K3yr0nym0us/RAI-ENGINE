use egui::epaint::{EllipseShape, Shape, StrokeKind};
use egui::{CornerRadius, FontId, Id, Rect, RichText, Sense, Stroke, TextureId};

use super::layout::{line_height_pts, range_action_value, truncate_chars};
use super::outcome::{HudAction, HudOutcome};
use super::snapshot::{
    ImageItem, ObjectItem, RadioItem, RangeItem, SelectItem, TextInputItem, TextItem,
};
use super::style::{
    COMMON_BORDER, COMMON_TEXT, COMMON_TEXT_MUTED, COMMON_TRACK, SELECTED_OUTLINE, color32,
    paint_common_frame, paint_selected_outline,
};

/// Caja de texto decorativa: etiqueta centrada y recortada a su rect (como
/// el raster viejo dentro de su caja, que no crece con el contenido). En
/// play con menú sensa el click para bloquear lo de debajo y disparar
/// `on_ui_click("<id>")`, igual que el viejo hit-test de menú. En edición
/// pinta primero su marco (cromado del editor) en su posición por z: el
/// glifo va siempre sobre el marco, como antes.
pub(super) fn draw_text_widget(
    ui: &mut egui::Ui,
    item: &TextItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let response = ui.interact(
        item.rect,
        Id::new(format!("hud_text:{}:{}", item.screen_key, item.id)),
        sense,
    );
    if interact && response.clicked() {
        outcome
            .actions
            .push(HudAction::UiClick(item.id.to_string()));
    }
    if let Some((fill, border)) = item.frame {
        let painter = ui.painter().with_clip_rect(ui.clip_rect());
        painter.add(Shape::rect_filled(item.rect, CornerRadius::ZERO, fill));
        painter.add(Shape::rect_stroke(
            item.rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        ));
        if item.selected && item.handle_radius > 0.0 {
            let discs = color32(SELECTED_OUTLINE);
            for corner in [
                item.rect.left_top(),
                item.rect.right_top(),
                item.rect.left_bottom(),
                item.rect.right_bottom(),
            ] {
                painter.add(Shape::Ellipse(EllipseShape {
                    center: corner,
                    radius: egui::Vec2::splat(item.handle_radius),
                    fill: discs,
                    stroke: Stroke::NONE,
                    angle: 0.0,
                }));
            }
        }
    }
    if !item.text.trim().is_empty() {
        let painter = ui.painter().with_clip_rect(item.rect);
        let galley = painter.layout(
            item.text.clone(),
            item.font_id.clone(),
            item.color,
            item.rect.width().max(1.0),
        );
        let pos = item.rect.center() - galley.size() * 0.5;
        painter.galley(pos, galley, item.color);
    }
}

/// Imagen del HUD: textura estirada a su rect (sin tinte ni radio en la
/// config, como el quad viejo). Click en play igual que en Text.
pub(super) fn draw_image_widget(
    ui: &mut egui::Ui,
    item: &ImageItem,
    texture: Option<TextureId>,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let response = ui.interact(
        item.rect,
        Id::new(format!("hud_image:{}:{}", item.screen_key, item.id)),
        sense,
    );
    if interact && response.clicked() {
        outcome
            .actions
            .push(HudAction::UiClick(item.id.to_string()));
    }
    if let Some(texture_id) = texture {
        ui.painter().image(
            texture_id,
            item.rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            item.tint,
        );
    }
    if item.selected {
        let painter = ui.painter().with_clip_rect(ui.clip_rect());
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
}

/// Object: el área egui reserva su bbox en la pila (bloqueo de click en
/// play, como el viejo `point_in_polygon` salvo que aquí manda el bbox);
/// el polígono en sí se sigue dibujando en su pase NDC (overlay gizmo +
/// atlas), sin pintar nada aquí para no duplicarlo.
pub(super) fn draw_object_widget(
    ui: &mut egui::Ui,
    item: &ObjectItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let response = ui.interact(
        item.rect,
        Id::new(format!("hud_object:{}:{}", item.screen_key, item.id)),
        sense,
    );
    if interact && response.clicked() {
        outcome
            .actions
            .push(HudAction::UiClick(item.id.to_string()));
    }
}

/// Campo de texto editable (`TextEdit` singleline: el tipo no define
/// multiline ni password). El valor vive en el snapshot (texto resuelto);
/// los cambios viajan como acción y se aplican al `TextValue` como literal
/// (igual que el tecleo viejo), truncados a `max_length`. En solo-lectura
/// el widget sigue sensando (foco y_keys consumidos por el host) pero los
/// cambios se descartan. En edición no es interactivo (lo pinta el editor
/// en su preview sin capturar).
pub(super) fn draw_text_input_widget(
    ui: &mut egui::Ui,
    item: &TextInputItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    let mut value = item.value.clone();
    let text_h = line_height_pts(ui, &item.font_id);
    let inset_y = ((item.rect.height() - text_h) * 0.5).max(0.0);
    let place_rect = Rect::from_min_size(
        egui::pos2(item.rect.min.x, item.rect.min.y + inset_y),
        egui::vec2(
            item.rect.width(),
            (item.rect.height() - 2.0 * inset_y).max(text_h),
        ),
    );
    let response = ui.place(
        place_rect,
        egui::TextEdit::singleline(&mut value)
            .hint_text(
                RichText::new(item.placeholder.clone())
                    .font(item.font_id.clone())
                    .color(color32(COMMON_TEXT_MUTED)),
            )
            .font(item.font_id.clone())
            .text_color(color32(COMMON_TEXT))
            .frame(egui::Frame::NONE)
            .desired_width(item.rect.width())
            .interactive(interact),
    );
    if interact && response.has_focus() {
        outcome.focused_text_input = Some(item.id);
        outcome.focused_widget_id = Some(response.id);
    }
    if interact && !item.read_only && response.changed() {
        let truncated = truncate_chars(&value, item.max_length);
        if truncated != item.value {
            outcome.actions.push(HudAction::TextChanged {
                screen_key: item.screen_key.clone(),
                id: item.id,
                value: truncated,
            });
        }
    }
}

/// Slider numérico `[min, max]` con paso: el valor se actualiza en vivo
/// durante el arrastre (acción por frame con `changed()`), igual que el
/// viejo arrastre por puntero, y se cuantiza con la regla de core. Sin
/// callbacks de script en el tipo (hoy tampoco los había): el valor queda
/// en la config. `min >= max` pinta solo la caja (degenerado).
pub(super) fn draw_range_widget(
    ui: &mut egui::Ui,
    item: &RangeItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    if item.min >= item.max {
        return;
    }
    let mut value = item.value;
    let mut slider = egui::Slider::new(&mut value, item.min..=item.max).show_value(false);
    if item.step > 0.0 {
        slider = slider.step_by(item.step as f64);
    }
    let text_h = line_height_pts(ui, &FontId::proportional(14.0));
    let inset_y = ((item.rect.height() - text_h) * 0.5).max(0.0);
    ui.add_space(inset_y);
    let response = ui.add_enabled(interact, slider);
    if response.has_focus() {
        // El foco de teclado es solo para los TextEdit (ver cabecera).
        response.surrender_focus();
    }
    if interact && response.changed() {
        let quantized = range_action_value(value, item.min, item.max, item.step);
        if quantized != item.value {
            outcome.actions.push(HudAction::RangeChanged {
                screen_key: item.screen_key.clone(),
                id: item.id,
                value: quantized,
            });
        }
    }
}

/// Desplegable: en play, `ComboBox` de egui (popup sobre el tema del
/// juego); en edición, la caja cerrada pintada con su chevron, sin popup
/// que capture. La selección viaja como acción al elegir en el popup.
pub(super) fn draw_select_widget(
    ui: &mut egui::Ui,
    item: &SelectItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected_edit {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    let current = item.options.get(item.selected).cloned().unwrap_or_default();

    if !interact {
        // Caja cerrada como el render viejo: texto a la izquierda con su
        // padding (4 % del ancho), truncado antes del chevron (13 %).
        let strip_w = item.rect.width() * 0.13;
        let pad = item.rect.width() * 0.04;
        let sep_x = item.rect.max.x - strip_w;
        let clip = Rect::from_min_max(
            egui::pos2(item.rect.min.x, item.rect.min.y),
            egui::pos2(sep_x, item.rect.max.y),
        );
        if !current.is_empty() {
            let text_painter = painter.with_clip_rect(clip);
            let galley = text_painter.layout(
                current.clone(),
                item.font_id.clone(),
                color32(COMMON_TEXT),
                (clip.width() - pad).max(1.0),
            );
            let pos = egui::pos2(
                item.rect.min.x + pad,
                item.rect.center().y - galley.size().y * 0.5,
            );
            text_painter.galley(pos, galley, color32(COMMON_TEXT));
        }
        painter.line_segment(
            [
                egui::pos2(sep_x, item.rect.min.y),
                egui::pos2(sep_x, item.rect.max.y),
            ],
            Stroke::new(1.0, color32(COMMON_TRACK)),
        );
        let cx = sep_x + strip_w * 0.5;
        let cy = item.rect.center().y;
        let half_w = strip_w * 0.30;
        let half_h = item.rect.height() * 0.20;
        painter.add(Shape::convex_polygon(
            vec![
                egui::pos2(cx - half_w, cy + half_h),
                egui::pos2(cx + half_w, cy + half_h),
                egui::pos2(cx, cy - half_h),
            ],
            color32(COMMON_TEXT),
            Stroke::NONE,
        ));
        return;
    }

    let text_h = line_height_pts(ui, &item.font_id);
    let inset_y = ((item.rect.height() - text_h) * 0.5).max(0.0);
    ui.add_space(inset_y);
    let mut picked: Option<usize> = None;
    let combo = egui::ComboBox::from_id_salt(format!("hud_select:{}:{}", item.screen_key, item.id))
        .selected_text(
            RichText::new(current)
                .font(item.font_id.clone())
                .color(color32(COMMON_TEXT)),
        )
        .width(item.rect.width());
    let inner = combo.show_ui(ui, |ui| {
        for (index, option) in item.options.iter().enumerate() {
            let label = RichText::new(option.clone())
                .font(item.font_id.clone())
                .color(color32(COMMON_TEXT));
            if ui.selectable_label(item.selected == index, label).clicked() {
                picked = Some(index);
            }
        }
    });
    if inner.response.has_focus() {
        inner.response.surrender_focus();
    }
    // El botón del ComboBox pinta su propio fondo del tema; el borde azul
    // común se repinta encima para conservar la caja del tipo.
    painter.add(Shape::rect_stroke(
        item.rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, color32(COMMON_BORDER)),
        StrokeKind::Inside,
    ));
    if let Some(index) = picked
        && index != item.selected
    {
        outcome.actions.push(HudAction::SelectChanged {
            screen_key: item.screen_key.clone(),
            id: item.id,
            index,
        });
    }
}

/// Grupo de radio: un `RadioButton` por fila sobre la caja común. El
/// click elige al momento (el viejo elegía al pulsar, no al soltar).
pub(super) fn draw_radio_widget(
    ui: &mut egui::Ui,
    item: &RadioItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected_edit {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    if item.options.is_empty() {
        return;
    }
    let row_h = item.rect.height() / item.options.len() as f32;
    let text_h = line_height_pts(ui, &item.font_id);
    let pad_x = item.rect.width() * 0.04;
    for (index, option) in item.options.iter().enumerate() {
        let row_y = item.rect.min.y + row_h * index as f32;
        let inset_y = ((row_h - text_h) * 0.5).max(0.0);
        let place_rect = Rect::from_min_size(
            egui::pos2(item.rect.min.x + pad_x, row_y + inset_y),
            egui::vec2((item.rect.width() - 2.0 * pad_x).max(1.0), text_h.max(1.0)),
        );
        let label = RichText::new(option.clone())
            .font(item.font_id.clone())
            .color(color32(COMMON_TEXT));
        let response = ui.place(
            place_rect,
            egui::RadioButton::new(item.selected == index, label),
        );
        if response.has_focus() {
            response.surrender_focus();
        }
        if interact && response.clicked() && item.selected != index {
            outcome.actions.push(HudAction::RadioChanged {
                screen_key: item.screen_key.clone(),
                id: item.id,
                index,
            });
        }
    }
}
