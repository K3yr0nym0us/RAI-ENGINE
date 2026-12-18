//! Widget egui de la barra de vida HUD del juego: fondo completo, relleno
//! según `current/max`, borde y texto `actual/max` centrado. Se pinta en el
//! pase egui de `egui_hud.rs` (play y preview en edición), igual que el
//! botón, dentro del orden por `z_index` del snapshot; este módulo solo
//! resuelve los datos ([`State::build_life_bar_draw`]) y pinta la barra
//! ya resuelta ([`paint_life_bar`]).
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
    pub screen_key: String,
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

fn scaled_alpha(color: Color32, alpha: f32) -> Color32 {
    if (alpha - 1.0).abs() < 1e-6 {
        return color;
    }
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let alpha = ((a as f32) * alpha.clamp(0.0, 1.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

impl State {
    /// Resuelve una barra de vida a puntos egui para el snapshot del HUD.
    /// La barra entra en el orden por `z_index` de su pantalla como cualquier
    /// otro elemento (ver `egui_hud::push_egui_hud_screen_items`): las
    /// capas jugador/menú las separan por pantalla, no por grupos de
    /// pintado. La fuente de proyecto a registrar esta frame se anexa a
    /// `fonts` (mismo contrato que el resto de snapshots).
    #[allow(clippy::too_many_arguments)]
    pub fn build_life_bar_draw(
        &mut self,
        bar: &PlayerUiLifeBar,
        screen_key: &str,
        transform: rai_engine_core::player_ui::HudAnimationTransform,
        viewport_pts: Vec2,
        round_scale: f32,
        selected: bool,
        show_handles: bool,
        fonts: &mut Vec<(String, String)>,
    ) -> LifeBarDraw {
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
        let authored =
            rai_engine_core::player_ui::hud_rect_with_transform(bar.ui_hud_rect(), transform);
        let rect = ndc_rect_to_points(
            effective_hud_rect(authored, viewport_pts.x, viewport_pts.y),
            viewport_pts,
        );
        let corner_radius = (bar.round.clamp(0.0, 64.0) * round_scale)
            .min(rect.width() * 0.5)
            .min(rect.height() * 0.5)
            .max(0.0);
        let alpha = transform.alpha.clamp(0.0, 1.0);
        LifeBarDraw {
            id: bar.id,
            screen_key: screen_key.to_string(),
            rect,
            corner_radius,
            border_weight: (bar.border_weight * round_scale).max(0.0),
            border_color: scaled_alpha(color32(bar.border_color), alpha),
            background_color: scaled_alpha(
                effective(bar.background_color, bar.transparency_background),
                alpha,
            ),
            fill_color: scaled_alpha(effective(bar.fill_color, bar.transparency_fill), alpha),
            fraction: bar.fraction(),
            text: if bar.show_text {
                bar.display_text()
            } else {
                String::new()
            },
            text_color: scaled_alpha(effective(bar.text_color, bar.transparency_text), alpha),
            font_id: FontId::new(font_size_pts.max(1.0), family),
            selected,
            handle_radius: if show_handles {
                0.008 * super::config::HUD_REFERENCE_HEIGHT_PX * 0.5 * round_scale
            } else {
                0.0
            },
        }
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
