use egui::epaint::{EllipseShape, Shape, StrokeKind};
use egui::{Id, Rect, Sense, Stroke, TextureId};

use super::outcome::{HudAction, HudOutcome};
use super::snapshot::ButtonDraw;
use super::style::{
    HOVER_OUTLINE_COLOR, color32, corner_radius, paint_selected_outline, state_color,
};

/// Widget de botón del HUD: interacción real de egui (`interact`) + pintado
/// exacto de la caja del catálogo (forma, fondo/borde por estado y etiqueta
/// centrada; imagen de fondo si lleva textura). En edición o sin menú el
/// widget solo sensa hover (la manipulación es del editor, como hasta
/// ahora). El click (soltar) se reporta como acción para el pase de
/// aplicación, donde se dispara el script una sola vez.
pub(super) fn draw_button_widget(
    ui: &mut egui::Ui,
    btn: &ButtonDraw,
    texture: Option<TextureId>,
    interact: bool,
    menu_open: bool,
    outcome: &mut HudOutcome,
) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let mut response = ui.interact(
        btn.rect,
        Id::new(format!("hud_button:{}:{}", btn.screen_key, btn.id)),
        sense,
    );
    if interact {
        if response.clicked() {
            outcome
                .actions
                .push(HudAction::UiClick(btn.script_key.clone()));
        }
        if response.hovered() {
            outcome.hovered_button_key = Some(btn.script_key.clone());
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    let hovered = btn.keyboard_focused || (interact && response.hovered());
    let pressed = btn.keyboard_pressed || (interact && response.is_pointer_button_down_on());
    let fill = state_color(
        btn.fill_base,
        btn.fill_hover,
        btn.fill_pressed,
        hovered,
        pressed,
    );
    let text_color = state_color(
        btn.text_base,
        btn.text_hover,
        btn.text_pressed,
        hovered,
        pressed,
    );
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let border =
        (btn.border_weight > 0.0).then(|| Stroke::new(btn.border_weight, btn.border_color));
    let rect_radius = if is_rect_shape(&btn.shape_type) {
        btn.corner_radius
    } else {
        0.0
    };
    if let Some(texture_id) = texture {
        // Botón con textura: imagen estirada al rect (como el quad viejo),
        // sin tinte de estado (el viejo tampoco lo aplicaba a la textura);
        // los colores de hover/pressed siguen mandando en la etiqueta.
        painter.image(
            texture_id,
            btn.rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            btn.texture_tint,
        );
    } else {
        match btn.shape_type.as_str() {
            "circle" => {
                painter.add(Shape::Ellipse(EllipseShape {
                    center: btn.rect.center(),
                    radius: btn.rect.size() * 0.5,
                    fill,
                    stroke: Stroke::NONE,
                    angle: 0.0,
                }));
            }
            "diamond" => {
                let rect = btn.rect;
                painter.add(Shape::convex_polygon(
                    vec![
                        egui::pos2(rect.center().x, rect.min.y),
                        egui::pos2(rect.max.x, rect.center().y),
                        egui::pos2(rect.center().x, rect.max.y),
                        egui::pos2(rect.min.x, rect.center().y),
                    ],
                    fill,
                    Stroke::NONE,
                ));
            }
            "triangle" => {
                let rect = btn.rect;
                painter.add(Shape::convex_polygon(
                    vec![
                        egui::pos2(rect.center().x, rect.min.y),
                        egui::pos2(rect.min.x, rect.max.y),
                        egui::pos2(rect.max.x, rect.max.y),
                    ],
                    fill,
                    Stroke::NONE,
                ));
            }
            _ => {
                painter.add(Shape::rect_filled(
                    btn.rect,
                    corner_radius(btn.corner_radius),
                    fill,
                ));
            }
        }
    }
    if let Some(stroke) = border {
        // El camino viejo dibuja el marco rectangular también en las formas
        // no rectangulares; se conserva esa paridad.
        painter.add(Shape::rect_stroke(
            btn.rect,
            corner_radius(rect_radius),
            stroke,
            StrokeKind::Inside,
        ));
    }
    if menu_open && hovered {
        // Contorno azul de foco del menú (el mismo tono que
        // `append_button_hover_outline` en el camino viejo).
        painter.add(Shape::rect_stroke(
            btn.rect,
            corner_radius(rect_radius),
            Stroke::new(1.0, color32(HOVER_OUTLINE_COLOR)),
            StrokeKind::Inside,
        ));
    }
    if btn.selected {
        paint_selected_outline(&painter, btn.rect, btn.handle_radius);
    }
    if !btn.text.trim().is_empty() {
        let text_painter = painter.with_clip_rect(btn.rect);
        let galley = text_painter.layout(
            btn.text.clone(),
            btn.font_id.clone(),
            text_color,
            btn.rect.width().max(1.0),
        );
        let pos = btn.rect.center() - galley.size() * 0.5;
        text_painter.galley(pos, galley, text_color);
    }
}

fn is_rect_shape(shape_type: &str) -> bool {
    !matches!(shape_type, "circle" | "diamond" | "triangle")
}
