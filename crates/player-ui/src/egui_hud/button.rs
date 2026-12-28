use egui::epaint::{EllipseShape, Shape, StrokeKind};
use egui::{Color32, Id, Rect, Sense, Stroke, TextureId};

use super::menu_button;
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
    let slot = is_slot_key(&btn.script_key);
    let sense = if interact && slot {
        Sense::click_and_drag()
    } else if interact {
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
            let pointer = response.interact_pointer_pos();
            outcome.actions.push(match (&btn.value, pointer) {
                (Some(_), Some(pointer)) => HudAction::UiStep {
                    key: btn.script_key.clone(),
                    direction: menu_button::click_direction(btn.rect, pointer.x),
                },
                _ => HudAction::UiClick(btn.script_key.clone()),
            });
        }
        if slot {
            drag_slot(ui, btn, &response, texture, outcome);
        }
        if response.hovered() || (slot && response.contains_pointer()) {
            outcome.hovered_button_key = Some(btn.script_key.clone());
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    let hovered = btn.keyboard_focused || (interact && response.hovered());
    let pressed = btn.keyboard_pressed || (interact && response.is_pointer_button_down_on());
    let menu =
        (btn.game_menu && btn.interact).then(|| menu_button::feedback(ui, btn, hovered, pressed));
    let fill = match &menu {
        Some(menu) => menu_button::mix(
            menu_button::mix(
                btn.fill_base,
                btn.fill_hover.unwrap_or(btn.fill_base),
                menu.lift,
            ),
            btn.fill_pressed.unwrap_or(btn.fill_base),
            menu.press,
        ),
        None => state_color(
            btn.fill_base,
            btn.fill_hover,
            btn.fill_pressed,
            hovered,
            pressed,
        ),
    };
    let mut text_color = state_color(
        btn.text_base,
        btn.text_hover,
        btn.text_pressed,
        hovered,
        pressed,
    );
    // The current tab reads as bright as a hovered one.
    if btn.selected_tab {
        text_color = btn.text_hover.unwrap_or(Color32::WHITE);
    }
    let rect = menu
        .as_ref()
        .map_or(btn.rect, |menu| menu_button::animated_rect(btn.rect, menu));
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let border =
        (btn.border_weight > 0.0).then(|| Stroke::new(btn.border_weight, btn.border_color));
    let rect_radius = if is_rect_shape(&btn.shape_type) {
        btn.corner_radius
    } else {
        0.0
    };
    if let Some(texture_id) = texture
        && btn.icon
    {
        // The picture of an item sits inside the slot, over its background.
        painter.rect_filled(rect, corner_radius(btn.corner_radius), fill);
        painter.image(
            texture_id,
            rect.shrink(rect.width() * 0.06),
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            btn.texture_tint,
        );
    } else if let Some(texture_id) = texture {
        // Botón con textura: imagen estirada al rect (como el quad viejo),
        // sin tinte de estado (el viejo tampoco lo aplicaba a la textura);
        // los colores de hover/pressed siguen mandando en la etiqueta.
        painter.image(
            texture_id,
            rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            btn.texture_tint,
        );
    } else {
        match btn.shape_type.as_str() {
            "circle" => {
                painter.add(Shape::Ellipse(EllipseShape {
                    center: rect.center(),
                    radius: rect.size() * 0.5,
                    fill,
                    stroke: Stroke::NONE,
                    angle: 0.0,
                }));
            }
            "diamond" => {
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
                    rect,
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
            rect,
            corner_radius(rect_radius),
            stroke,
            StrokeKind::Inside,
        ));
    }
    if let Some(menu) = &menu {
        menu_button::paint_accents(&painter, btn, rect, menu);
    } else if menu_open && hovered {
        // Contorno azul de foco del menú (el mismo tono que
        // `append_button_hover_outline` en el camino viejo).
        painter.add(Shape::rect_stroke(
            rect,
            corner_radius(rect_radius),
            Stroke::new(1.0, color32(HOVER_OUTLINE_COLOR)),
            StrokeKind::Inside,
        ));
    }
    if btn.selected {
        paint_selected_outline(&painter, rect, btn.handle_radius);
    }
    if let Some(value) = &btn.value {
        let still = menu_button::Feedback {
            lift: 0.0,
            press: 0.0,
        };
        let feedback = menu.as_ref().unwrap_or(&still);
        menu_button::paint_setting(&painter, btn, rect, value, text_color, feedback);
    } else if !btn.text.trim().is_empty() {
        let text_painter = painter.with_clip_rect(rect);
        let galley = text_painter.layout(
            btn.text.clone(),
            btn.font_id.clone(),
            text_color,
            rect.width().max(1.0),
        );
        let pos = rect.center() - galley.size() * 0.5;
        text_painter.galley(pos, galley, text_color);
    }
}

/// `slot_N` (inventory) and `belt_N` buttons can be dragged.
fn is_slot_key(key: &str) -> bool {
    key.strip_prefix("slot_")
        .or_else(|| key.strip_prefix("belt_"))
        .is_some_and(|number| number.parse::<u16>().is_ok())
}

/// Picks the slot up, shows its picture under the pointer and reports the
/// slot it is released on.
fn drag_slot(
    ui: &egui::Ui,
    btn: &ButtonDraw,
    response: &egui::Response,
    texture: Option<TextureId>,
    outcome: &mut HudOutcome,
) {
    response.dnd_set_drag_payload(btn.script_key.clone());
    if let Some(from) = response.dnd_release_payload::<String>()
        && *from != btn.script_key
    {
        outcome.actions.push(HudAction::SlotDrop {
            from: from.as_ref().clone(),
            to: btn.script_key.clone(),
        });
    }
    if response.dragged()
        && let Some(pointer) = ui.ctx().pointer_interact_pos()
    {
        outcome.cursor_icon = Some(egui::CursorIcon::Grabbing);
        if let Some(texture) = texture {
            let layer = egui::LayerId::new(egui::Order::Tooltip, Id::new("hud_slot_drag_preview"));
            ui.ctx().layer_painter(layer).image(
                texture,
                Rect::from_center_size(pointer, btn.rect.size() * 0.8),
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                btn.texture_tint,
            );
        }
    }
}

fn is_rect_shape(shape_type: &str) -> bool {
    !matches!(shape_type, "circle" | "diamond" | "triangle")
}
