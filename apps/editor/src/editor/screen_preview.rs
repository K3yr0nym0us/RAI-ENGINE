//! Editor-only preview of the device screen the game is framed for.
//!
//! It only shrinks the rect of the engine viewport inside the central panel,
//! so render, picking, HUD and screenshots follow it. Never saved nor built.

use egui::{Rect, pos2};

/// Long side over short side of a current phone screen (19.5:9).
const PHONE_ASPECT: f32 = 19.5 / 9.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenPreview {
    /// The viewport fills the central panel.
    #[default]
    Monitor,
    PhonePortrait,
}

impl ScreenPreview {
    /// The other screen: the top bar button flips between both.
    pub fn toggled(self) -> Self {
        match self {
            Self::Monitor => Self::PhonePortrait,
            Self::PhonePortrait => Self::Monitor,
        }
    }

    fn aspect(self) -> Option<f32> {
        match self {
            Self::Monitor => None,
            Self::PhonePortrait => Some(PHONE_ASPECT.recip()),
        }
    }

    /// Largest rect of this screen centred in `area` (egui points), with its
    /// edges on whole physical pixels so the scene and the bars leave no seam.
    pub fn fit(self, area: Rect, pixels_per_point: f32) -> Rect {
        let Some(aspect) = self.aspect() else {
            return area;
        };
        let min_x = (area.min.x * pixels_per_point).round();
        let min_y = (area.min.y * pixels_per_point).round();
        let free_width = (area.max.x * pixels_per_point).round() - min_x;
        let free_height = (area.max.y * pixels_per_point).round() - min_y;
        if free_width < 1.0 || free_height < 1.0 {
            return area;
        }
        let (width, height) = if free_width / free_height > aspect {
            (
                (free_height * aspect).round().clamp(1.0, free_width),
                free_height,
            )
        } else {
            (
                free_width,
                (free_width / aspect).round().clamp(1.0, free_height),
            )
        };
        let x = min_x + ((free_width - width) * 0.5).floor();
        let y = min_y + ((free_height - height) * 0.5).floor();
        Rect::from_min_max(
            pos2(x / pixels_per_point, y / pixels_per_point),
            pos2(
                (x + width) / pixels_per_point,
                (y + height) / pixels_per_point,
            ),
        )
    }
}

/// Parts of `area` around `screen`: top, bottom, left and right.
fn bars(area: Rect, screen: Rect) -> [Rect; 4] {
    [
        Rect::from_min_max(area.min, pos2(area.max.x, screen.min.y)),
        Rect::from_min_max(pos2(area.min.x, screen.max.y), area.max),
        Rect::from_min_max(
            pos2(area.min.x, screen.min.y),
            pos2(screen.min.x, screen.max.y),
        ),
        Rect::from_min_max(
            pos2(screen.max.x, screen.min.y),
            pos2(area.max.x, screen.max.y),
        ),
    ]
}

/// Covers what the engine does not draw; those pixels are otherwise undefined.
pub fn paint_bars(painter: &egui::Painter, area: Rect, screen: Rect) {
    if screen == area {
        return;
    }
    for bar in bars(area, screen) {
        if bar.is_positive() {
            painter.rect_filled(bar, 0.0, crate::editor::theme::PREVIEW_BARS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(268.0, 46.0), egui::vec2(width, height))
    }

    #[test]
    fn monitor_fills_the_central_area() {
        let area = area(744.0, 554.0);
        assert_eq!(ScreenPreview::Monitor.fit(area, 1.5), area);
        assert_eq!(ScreenPreview::default(), ScreenPreview::Monitor);
    }

    #[test]
    fn portrait_uses_the_full_height_and_centres_horizontally() {
        let screen = ScreenPreview::PhonePortrait.fit(area(1000.0, 650.0), 1.0);
        assert_eq!(screen.size(), egui::vec2(300.0, 650.0));
        assert_eq!(screen.min, pos2(268.0 + 350.0, 46.0));
    }

    #[test]
    fn screen_stays_inside_small_and_scaled_areas() {
        let mode = ScreenPreview::PhonePortrait;
        {
            for pixels_per_point in [1.0, 1.25, 1.5, 1.75] {
                for (width, height) in [(364.0, 160.0), (101.0, 700.0), (1.0, 1.0), (1384.0, 701.0)]
                {
                    let area = area(width, height);
                    let screen = mode.fit(area, pixels_per_point);
                    assert!(
                        area.expand(1.0).contains_rect(screen),
                        "{mode:?} {screen:?}"
                    );
                    let edge = screen.min.x * pixels_per_point;
                    assert!((edge - edge.round()).abs() < 0.001);
                    assert!(screen.width() > 0.0 && screen.height() > 0.0);
                }
            }
        }
    }

    #[test]
    fn the_button_flips_between_both_screens() {
        let phone = ScreenPreview::Monitor.toggled();
        assert_eq!(phone, ScreenPreview::PhonePortrait);
        assert_eq!(phone.toggled(), ScreenPreview::Monitor);
    }

    #[test]
    fn empty_area_is_left_untouched() {
        let area = area(0.0, 300.0);
        assert_eq!(ScreenPreview::PhonePortrait.fit(area, 1.0), area);
    }

    #[test]
    fn bars_and_screen_cover_the_area_without_overlap() {
        let area = area(1000.0, 650.0);
        let screen = ScreenPreview::PhonePortrait.fit(area, 1.0);
        let covered: f32 = bars(area, screen)
            .iter()
            .filter(|bar| bar.is_positive())
            .map(|bar| bar.area())
            .sum();
        assert_eq!(covered + screen.area(), area.area());
    }
}
