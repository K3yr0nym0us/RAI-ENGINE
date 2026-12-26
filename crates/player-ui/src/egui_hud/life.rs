//! Widget egui de la barra de vida HUD del juego: fondo completo, relleno
//! seg�n `current/max`, borde y texto `actual/max` centrado. Se pinta en el
//! pase egui de `egui_hud.rs` (play y preview en edici�n), igual que el
//! bot�n, dentro del orden por `z_index` del snapshot; este m�dulo solo
//! resuelve los datos ([`build_life_bar_draw`]) y pinta la barra
//! ya resuelta ([`paint_life_bar`]).

use egui::epaint::{Shape, StrokeKind};
use egui::{Color32, CornerRadius, FontId, Rect, Stroke, Vec2};
use rai_engine_core::player_ui::HUD_REFERENCE_HEIGHT_PX;
use rai_engine_core::player_ui::config::{
    HasUiHudRect, PlayerLife, PlayerUiLifeBar, effective_hud_rect,
};

use super::layout::ndc_rect_to_points;
use super::snapshot_build::HudSnapshotSource;
use super::style::{color32, scaled_alpha};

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
    /// Fracci�n de relleno `current/max` ya clampeada a `0..=1`.
    pub fraction: f32,
    pub text: String,
    pub text_color: Color32,
    pub font_id: FontId,
    pub selected: bool,
    pub handle_radius: f32,
}

fn corner_radius(radius_pts: f32) -> CornerRadius {
    CornerRadius::same(radius_pts.round().clamp(0.0, 255.0) as u8)
}

fn effective(color: [f32; 4], transparency: f32) -> Color32 {
    let mut c = color;
    c[3] *= transparency.clamp(0.0, 1.0);
    color32(c)
}

/// Resuelve una barra de vida a puntos egui para el snapshot del HUD.
/// La fuente de proyecto a registrar esta frame se anexa a `fonts`.
#[allow(clippy::too_many_arguments)]
pub fn build_life_bar_draw(
    source: &mut impl HudSnapshotSource,
    bar: &PlayerUiLifeBar,
    life: &PlayerLife,
    screen_key: &str,
    transform: rai_engine_core::player_ui::HudAnimationTransform,
    viewport_pts: Vec2,
    round_scale: f32,
    selected: bool,
    show_handles: bool,
    fonts: &mut Vec<(String, String)>,
) -> LifeBarDraw {
    let what = format!("barra de vida {}", bar.id);
    let family = source.hud_font_family(&bar.font_path, &bar.font_name, &what, fonts);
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
        fraction: life.fraction(),
        text: if bar.show_text {
            life.display_text()
        } else {
            String::new()
        },
        text_color: scaled_alpha(effective(bar.text_color, bar.transparency_text), alpha),
        font_id: FontId::new(font_size_pts.max(1.0), family),
        selected,
        handle_radius: if show_handles {
            0.008 * HUD_REFERENCE_HEIGHT_PX * 0.5 * round_scale
        } else {
            0.0
        },
    }
}

/// Pinta una barra: fondo completo, relleno a la izquierda con la fracci�n
/// de vida, borde, texto centrado y contorno de selecci�n en edici�n.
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
        // snapshot calcula para el gizmo); radio 0 en multiselecci�n.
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
