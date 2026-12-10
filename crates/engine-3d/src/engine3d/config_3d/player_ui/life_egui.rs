//! Widget egui de la barra de vida HUD del juego: fondo completo, relleno
//! según `current/max`, borde y texto `actual/max` centrado. Se pinta en el
//! pase egui de `egui_hud.rs` (play y preview en edición), igual que el
//! botón; `egui_hud::render_egui_hud` obtiene el snapshot con
//! [`State::egui_life_bar_snapshot`] y llama a [`paint_life_bar`] por barra.
//!
//! Este módulo es autónomo a propósito (conversión NDC→puntos y color
//! propios): no depende de los helpers privados de `egui_hud.rs`, en plena
//! migración, para que el hook de integración sea de dos líneas.

use egui::epaint::{Shape, StrokeKind};
use egui::{Color32, CornerRadius, FontFamily, FontId, Rect, Stroke, Vec2};

use super::config::{HasUiHudRect, PlayerUiLifeBar, UiHudRect, effective_hud_rect};
use crate::engine3d::engine::State;

/// Datos ya resueltos (puntos egui, colores efectivos, fuente) de una barra.
pub struct LifeBarDraw {
    pub id: u32,
    pub rect: Rect,
    pub corner_radius: f32,
    pub border_weight: f32,
    pub border_color: Color32,
    pub background_color: Color32,
    pub fill_color: Color32,
    /// Fracción de relleno `current/max` ya clampeada a `0..=1`.
    pub fraction: f32,
    pub text: String,
    pub text_color: Color32,
    pub font_id: FontId,
    pub selected: bool,
    pub handle_radius: f32,
}

fn color32(color: [f32; 4]) -> Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        channel(color[3]),
    )
}

fn ndc_rect_to_points(rect: UiHudRect, viewport_pts: Vec2) -> Rect {
    let x = (rect.center_x - rect.width * 0.5 + 1.0) * 0.5 * viewport_pts.x;
    let y = (1.0 - (rect.center_y + rect.height * 0.5)) * 0.5 * viewport_pts.y;
    Rect::from_min_size(
        egui::pos2(x, y),
        egui::vec2(
            rect.width.max(0.0) * 0.5 * viewport_pts.x,
            rect.height.max(0.0) * 0.5 * viewport_pts.y,
        ),
    )
}

fn corner_radius(radius_pts: f32) -> CornerRadius {
    CornerRadius::same(radius_pts.round().clamp(0.0, 255.0) as u8)
}

fn effective(color: [f32; 4], transparency: f32) -> Color32 {
    let mut c = color;
    c[3] *= transparency.clamp(0.0, 1.0);
    color32(c)
}

impl State {
    /// Snapshot de las barras de vida de las pantallas compuestas, en puntos
    /// egui. Devuelve `(bajo_el_menú, sobre_el_menú, fuentes)`: en play con
    /// menú abierto, las barras del jugador van bajo los items del menú y
    /// las del menú sobre ellos; con una sola capa (edición o sin menú) todo
    /// va en el segundo grupo, como siempre. Las fuentes son las de proyecto
    /// a registrar en egui esta frame (mismo contrato que el resto de
    /// snapshots).
    pub fn egui_life_bar_snapshot(
        &mut self,
        viewport_pts: Vec2,
        ppp: f32,
    ) -> (Vec<LifeBarDraw>, Vec<LifeBarDraw>, Vec<(String, String)>) {
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            return (Vec::new(), Vec::new(), Vec::new());
        }
        let under_menu = layers.len() > 1;
        // Uniform layout scale (same source as rects): ref px -> points.
        let round_scale = super::config::hud_layout_scale(viewport_pts.x, viewport_pts.y);
        // Selección efectiva de edición (marcas múltiples o única heredada);
        // sin exactamente una, sin discos de resize.
        let effective_marked = if self.player_ui_edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        let show_handles = effective_marked.len() == 1;
        let mut below_menu = Vec::new();
        let mut above_menu = Vec::new();
        let mut fonts = Vec::new();
        for (key, is_menu_layer) in &layers {
            let bars: Vec<PlayerUiLifeBar> = self
                .player_ui_life_bars
                .get(key)
                .cloned()
                .unwrap_or_default();
            for bar in &bars {
                if !(self.player_ui_edit_active || bar.visible) {
                    continue;
                }
                let (family, register) = if bar.font_path.trim().is_empty() {
                    (FontFamily::Proportional, None)
                } else {
                    match self.i18n.ensure_font(&bar.font_path, &bar.font_name) {
                        Ok(rai_engine_core::text::FontFamily::Custom(alias)) => {
                            let register = Some((bar.font_path.clone(), alias.clone()));
                            (FontFamily::Name(alias.into()), register)
                        }
                        Ok(_) => (FontFamily::Proportional, None),
                        Err(_) => (FontFamily::Proportional, None),
                    }
                };
                if let Some(register) = register {
                    fonts.push(register);
                }
                let font_size_pts = bar.font_size * round_scale;
                let rect = ndc_rect_to_points(
                    effective_hud_rect(bar.ui_hud_rect(), viewport_pts.x, viewport_pts.y),
                    viewport_pts,
                );
                let corner_radius = (bar.round.clamp(0.0, 64.0) * round_scale)
                    .min(rect.width() * 0.5)
                    .min(rect.height() * 0.5)
                    .max(0.0);
                let draw = LifeBarDraw {
                    id: bar.id,
                    rect,
                    corner_radius,
                    border_weight: (bar.border_weight * round_scale).max(0.0),
                    border_color: color32(bar.border_color),
                    background_color: effective(bar.background_color, bar.transparency_background),
                    fill_color: effective(bar.fill_color, bar.transparency_fill),
                    fraction: bar.fraction(),
                    text: if bar.show_text {
                        bar.display_text()
                    } else {
                        String::new()
                    },
                    text_color: effective(bar.text_color, bar.transparency_text),
                    font_id: FontId::new(font_size_pts.max(1.0), family),
                    selected: effective_marked.contains(
                        &rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::LifeBar(
                            bar.id,
                        ),
                    ),
                    handle_radius: if show_handles {
                        0.008 * super::config::HUD_REFERENCE_HEIGHT_PX * 0.5 * round_scale
                    } else {
                        0.0
                    },
                };
                if under_menu && !is_menu_layer {
                    below_menu.push(draw);
                } else {
                    above_menu.push(draw);
                }
            }
        }
        let _ = ppp;
        (below_menu, above_menu, fonts)
    }
}

/// Pinta una barra: fondo completo, relleno a la izquierda con la fracción
/// de vida, borde, texto centrado y contorno de selección en edición.
pub fn paint_life_bar(ui: &mut egui::Ui, bar: &LifeBarDraw) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let radius = corner_radius(bar.corner_radius);
    painter.add(Shape::rect_filled(bar.rect, radius, bar.background_color));

    let fill_width = bar.rect.width() * bar.fraction.clamp(0.0, 1.0);
    if fill_width > 0.0 {
        let fill_rect =
            Rect::from_min_size(bar.rect.min, egui::vec2(fill_width, bar.rect.height()));
        let fill_radius = corner_radius(
            bar.corner_radius
                .min(fill_width * 0.5)
                .min(bar.rect.height() * 0.5),
        );
        painter.add(Shape::rect_filled(fill_rect, fill_radius, bar.fill_color));
    }

    if bar.border_weight > 0.0 {
        painter.add(Shape::rect_stroke(
            bar.rect,
            radius,
            Stroke::new(bar.border_weight, bar.border_color),
            StrokeKind::Inside,
        ));
    }

    if bar.selected {
        let outline = Color32::from_rgba_unmultiplied(255, 217, 51, 242);
        painter.add(Shape::rect_stroke(
            bar.rect.expand(1.0),
            CornerRadius::ZERO,
            Stroke::new(1.0, outline),
            StrokeKind::Inside,
        ));
        // Discos de esquina para el resize por drag (mismo radio que el
        // snapshot calcula para el gizmo); radio 0 en multiselección.
        if bar.handle_radius > 0.0 {
            let radius = bar.handle_radius.max(1.5);
            for corner in [
                bar.rect.min,
                egui::Pos2::new(bar.rect.max.x, bar.rect.min.y),
                egui::Pos2::new(bar.rect.min.x, bar.rect.max.y),
                bar.rect.max,
            ] {
                painter.add(Shape::circle_filled(corner, radius, outline));
            }
        }
    }

    if !bar.text.trim().is_empty() {
        let text_painter = painter.with_clip_rect(bar.rect);
        let galley = text_painter.layout(
            bar.text.clone(),
            bar.font_id.clone(),
            bar.text_color,
            bar.rect.width().max(1.0),
        );
        let pos = bar.rect.center() - galley.size() * 0.5;
        text_painter.galley(pos, galley, bar.text_color);
    }
}
