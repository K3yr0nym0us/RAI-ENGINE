//! Comparador antes/después y helpers puros de layout.

use egui::{Color32, FontId, Sense, Stroke, StrokeKind};

/// Fraction in `0..=1` for a pointer x-position over `rect` (0 at the left
/// edge, 1 at the right), clamped. Degenerate rects (width <= EPSILON —
/// e.g. a not-yet-laid-out frame) and non-finite pointers yield `0.5` so
/// the divider stays centered instead of pinning to an edge.
#[must_use]
pub(crate) fn split_fraction_at(pointer_x: f32, rect: egui::Rect) -> f32 {
    if rect.width() <= f32::EPSILON || !pointer_x.is_finite() {
        return 0.5;
    }
    ((pointer_x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}

/// X coordinate of the divider for a stored `fraction` (clamped to
/// `0..=1`; non-finite fractions fall back to the center) inside `rect`.
#[must_use]
pub(crate) fn split_handle_x(rect: egui::Rect, fraction: f32) -> f32 {
    let t = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.5
    };
    rect.left() + rect.width() * t
}

/// Clip rect covering the right-hand part of `rect`: from the divider at
/// `fraction` to the right edge (the "after" side of a split comparison).
#[must_use]
pub(crate) fn split_after_clip_rect(rect: egui::Rect, fraction: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(split_handle_x(rect, fraction), rect.top()),
        rect.right_bottom(),
    )
}

/// Size fitting an `img_w`x`img_h` image inside
/// `available_width` x `max_height`, preserving aspect. Any non-positive
/// or non-finite input (or a zero image dimension) yields `Vec2::ZERO`.
#[must_use]
pub(crate) fn aspect_fit_size(
    available_width: f32,
    max_height: f32,
    img_w: u32,
    img_h: u32,
) -> egui::Vec2 {
    if img_w == 0
        || img_h == 0
        || !available_width.is_finite()
        || !max_height.is_finite()
        || available_width <= 0.0
        || max_height <= 0.0
    {
        return egui::Vec2::ZERO;
    }
    let scale = (available_width / img_w as f32).min(max_height / img_h as f32);
    egui::vec2(img_w as f32 * scale, img_h as f32 * scale)
}

/// Joins a badge `label` and its `dims` ("Before · 2048×2048"), skipping
/// whichever part is empty.
fn split_badge_text(label: &str, dims: &str) -> String {
    match (label.is_empty(), dims.is_empty()) {
        (true, _) => dims.to_owned(),
        (_, true) => label.to_owned(),
        (false, false) => format!("{label} · {dims}"),
    }
}

/// Badge footprint (text + padding) for a split-comparison label, or
/// `Vec2::ZERO` when the text is empty.
fn split_badge_size(painter: &egui::Painter, text: &str) -> egui::Vec2 {
    if text.is_empty() {
        return egui::Vec2::ZERO;
    }
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.0),
        crate::theme::TEXT,
    );
    galley.size() + egui::vec2(12.0, 6.0)
}

/// Paints one badge (label + dims) in a top corner of `image_rect` over a
/// translucent theme-dark backing (`SIDEBAR_BG` at ~62% alpha), so the
/// text stays readable over bright textures. `size` comes from
/// [`split_badge_size`]; `shift_down` drops the badge a row when the
/// opposite corner badge would collide (narrow, tall images).
fn paint_split_badge(
    painter: &egui::Painter,
    image_rect: egui::Rect,
    text: &str,
    size: egui::Vec2,
    align_right: bool,
    shift_down: f32,
) {
    if text.is_empty() || size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    let min = if align_right {
        egui::pos2(
            image_rect.right() - 6.0 - size.x,
            image_rect.top() + 6.0 + shift_down,
        )
    } else {
        egui::pos2(image_rect.left() + 6.0, image_rect.top() + 6.0 + shift_down)
    };
    let badge_rect = egui::Rect::from_min_size(min, size);
    painter.rect_filled(
        badge_rect,
        egui::CornerRadius::same(4),
        crate::theme::SIDEBAR_BG.linear_multiply(0.62),
    );
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.0),
        crate::theme::TEXT,
    );
    painter.galley(
        badge_rect.left_top() + egui::vec2(6.0, 3.0),
        galley,
        crate::theme::TEXT,
    );
}

/// Before/after image comparison: both textures share one aspect-fitted,
/// horizontally centered image rect (full available width, height capped
/// at `max_height`; the before/after pair shares aspect, so the size
/// comes from `before`). `before` fills the rect, `after` is clipped to
/// the right of a draggable vertical divider, with label+dims badges in
/// the top corners. `fraction` (0 = all before, 1 = all after) is owned
/// by the caller; labels arrive already translated. Pressing anywhere on
/// the image moves the divider there on the press frame itself. Returns
/// `true` when `fraction` changed. Zero-sized textures allocate no height.
pub fn split_image_compare(
    ui: &mut egui::Ui,
    before: &egui::TextureHandle,
    after: &egui::TextureHandle,
    before_label: &str,
    after_label: &str,
    before_dims: &str,
    after_dims: &str,
    fraction: &mut f32,
    max_height: f32,
) -> bool {
    let available_width = ui.available_width();
    let [raw_w, raw_h] = before.size();
    let fitted = aspect_fit_size(
        available_width,
        max_height,
        u32::try_from(raw_w).unwrap_or(u32::MAX),
        u32::try_from(raw_h).unwrap_or(u32::MAX),
    );
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(available_width.max(0.0), fitted.y), sense);
    if fitted.x <= 0.0 || fitted.y <= 0.0 {
        return false;
    }

    // Keep the stored fraction usable even if a caller persisted garbage.
    *fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.5
    };
    // Letterboxed horizontally inside the allocation (tall images); the
    // pointer maps onto this rect, not the allocation.
    let offset_x = ((rect.width() - fitted.x) * 0.5).max(0.0);
    let image_rect = egui::Rect::from_min_size(rect.min + egui::vec2(offset_x, 0.0), fitted);

    let mut changed = false;
    // Direct-manipulation surface (unlike `range_slider`, whose value only
    // matters on release): `is_pointer_button_down_on` is true from the
    // press frame, so press-and-hold jumps the divider immediately instead
    // of waiting out egui's click-vs-drag decision (movement past ~6pt or
    // release), which reads as a frozen slider while the pointer is held.
    if enabled
        && (response.is_pointer_button_down_on() || response.dragged() || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let next = split_fraction_at(pointer.x, image_rect);
        if (next - *fraction).abs() > 1e-6 {
            *fraction = next;
            changed = true;
        }
    }
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
    } else {
        response
    };
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    let painter = ui.painter();
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    // Backdrop for alpha textures, then before full-bleed and after
    // clipped right of the divider; border last so images don't cover it
    // (square corners: the painted images are square too).
    painter.rect_filled(
        image_rect,
        egui::CornerRadius::same(0),
        crate::theme::PANEL_BG,
    );
    painter.image(before.id(), image_rect, uv, Color32::WHITE);
    painter
        .with_clip_rect(split_after_clip_rect(image_rect, *fraction))
        .image(after.id(), image_rect, uv, Color32::WHITE);
    painter.rect(
        image_rect,
        egui::CornerRadius::same(0),
        Color32::TRANSPARENT,
        Stroke::new(1.0, crate::theme::BORDER),
        StrokeKind::Inside,
    );

    // Divider with a light halo under the accent line/knob so it stays
    // visible over bright or accent-colored textures.
    let handle_x = split_handle_x(image_rect, *fraction);
    let ends = [
        egui::pos2(handle_x, image_rect.top()),
        egui::pos2(handle_x, image_rect.bottom()),
    ];
    painter.line_segment(ends, Stroke::new(4.0, crate::theme::TEXT));
    painter.line_segment(ends, Stroke::new(2.0, crate::theme::ACCENT));
    let center = egui::pos2(handle_x, image_rect.center().y);
    painter.circle_filled(center, 10.5, crate::theme::TEXT);
    painter.circle_filled(center, 8.5, crate::theme::ACCENT);

    let before_text = split_badge_text(before_label, before_dims);
    let after_text = split_badge_text(after_label, after_dims);
    let before_size = split_badge_size(painter, &before_text);
    let after_size = split_badge_size(painter, &after_text);
    paint_split_badge(painter, image_rect, &before_text, before_size, false, 0.0);
    // Narrow (tall) images: drop the right badge below the left one
    // instead of painting over it.
    let right_badge_left = image_rect.right() - 6.0 - after_size.x;
    let left_badge_right = image_rect.left() + 6.0 + before_size.x;
    let after_shift = if right_badge_left < left_badge_right + 4.0 {
        before_size.y + 4.0
    } else {
        0.0
    };
    paint_split_badge(
        painter,
        image_rect,
        &after_text,
        after_size,
        true,
        after_shift,
    );
    changed
}

#[cfg(test)]
mod tests {
    use super::{
        aspect_fit_size, split_after_clip_rect, split_badge_text, split_fraction_at,
        split_handle_x, split_image_compare,
    };

    fn assert_size_close(actual: egui::Vec2, expected: egui::Vec2) {
        assert!(
            (actual.x - expected.x).abs() < 0.05 && (actual.y - expected.y).abs() < 0.05,
            "expected {expected:?}, got {actual:?}"
        );
    }

    #[test]
    fn split_fraction_clamps_to_the_rect() {
        let rect = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(300.0, 50.0));
        assert_eq!(split_fraction_at(50.0, rect), 0.0);
        assert_eq!(split_fraction_at(100.0, rect), 0.0);
        assert_eq!(split_fraction_at(200.0, rect), 0.5);
        assert_eq!(split_fraction_at(300.0, rect), 1.0);
        assert_eq!(split_fraction_at(350.0, rect), 1.0);
    }

    #[test]
    fn split_fraction_is_centered_on_degenerate_rects() {
        let zero_width = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(0.0, 50.0));
        assert_eq!(split_fraction_at(10.0, zero_width), 0.5);
        let tiny =
            egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(f32::EPSILON * 0.5, 50.0));
        assert_eq!(split_fraction_at(10.0, tiny), 0.5);
    }

    #[test]
    fn split_handle_x_clamps_the_stored_fraction() {
        let rect = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(300.0, 50.0));
        assert_eq!(split_handle_x(rect, -1.0), 100.0);
        assert_eq!(split_handle_x(rect, 0.0), 100.0);
        assert_eq!(split_handle_x(rect, 0.5), 200.0);
        assert_eq!(split_handle_x(rect, 1.0), 300.0);
        assert_eq!(split_handle_x(rect, 2.0), 300.0);
        assert_eq!(split_handle_x(rect, f32::NAN), 200.0);
    }

    #[test]
    fn split_after_clip_rect_starts_at_the_divider() {
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 10.0), egui::pos2(100.0, 60.0));
        let clip = split_after_clip_rect(rect, 0.5);
        assert_eq!(clip.min, egui::pos2(50.0, 10.0));
        assert_eq!(clip.max, egui::pos2(100.0, 60.0));
        // Out-of-range fractions clamp, so the clip never leaves the rect.
        assert_eq!(split_after_clip_rect(rect, -1.0).min.x, 0.0);
        assert_eq!(split_after_clip_rect(rect, 2.0).min.x, 100.0);
    }

    /// Regression test for the press-to-jump trap: egui's `Sense::click_and_drag`
    /// defers the click-vs-drag decision until the pointer moves past ~6pt or
    /// is released, so without this a press-and-hold leaves the divider frozen until
    /// release. The widget must jump on the press frame itself
    /// (`is_pointer_button_down_on`), then keep following the pointer.
    #[test]
    fn split_compare_press_jumps_fraction_immediately() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let before = ctx.load_texture(
            "split_press_test_before",
            egui::ColorImage::filled([400, 100], egui::Color32::RED),
            egui::TextureOptions::LINEAR,
        );
        let after = ctx.load_texture(
            "split_press_test_after",
            egui::ColorImage::filled([400, 100], egui::Color32::BLUE),
            egui::TextureOptions::LINEAR,
        );
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 200.0));

        fn run_frame(
            ctx: &egui::Context,
            before: &egui::TextureHandle,
            after: &egui::TextureHandle,
            fraction: &mut f32,
            screen: egui::Rect,
            rect_out: &mut Option<egui::Rect>,
            time: f64,
            events: Vec<egui::Event>,
        ) -> bool {
            let mut changed = false;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        changed = split_image_compare(
                            ui, before, after, "Before", "After", "400×100", "400×100", fraction,
                            100.0,
                        );
                        *rect_out = Some(ui.min_rect());
                    });
            })
            .drop_without_applying_deltas();
            changed
        }

        fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }
        }

        let mut fraction = 0.5f32;
        let mut rect: Option<egui::Rect> = None;
        // Settle frame: registers the widget rect the press hit-test needs.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.0,
            Vec::new(),
        );
        let laid_out = rect.expect("widget laid out on the settle frame");
        let at = |t: f32| egui::pos2(laid_out.left() + laid_out.width() * t, laid_out.center().y);

        // Press at 25%: the divider must jump THIS frame, not on release.
        let changed = run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.1,
            vec![press(at(0.25), true)],
        );
        assert!(changed, "press frame must report the fraction change");
        assert!(
            (fraction - 0.25).abs() < 0.01,
            "press-and-hold must jump immediately, got fraction {fraction}"
        );

        // Move while held: the divider follows.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.2,
            vec![egui::Event::PointerMoved(at(0.75))],
        );
        assert!(
            (fraction - 0.75).abs() < 0.01,
            "held pointer move must drag the divider, got fraction {fraction}"
        );

        // Hold still (no events): the fraction stays put.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.3,
            Vec::new(),
        );
        assert!(
            (fraction - 0.75).abs() < 0.01,
            "holding still must keep the fraction, got fraction {fraction}"
        );

        // Release at 75%, then a fresh press at 90% jumps on its press frame.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.4,
            vec![press(at(0.75), false)],
        );
        let changed = run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.5,
            vec![press(at(0.9), true)],
        );
        assert!(
            changed,
            "second press frame must report the fraction change"
        );
        assert!(
            (fraction - 0.9).abs() < 0.01,
            "second press must jump immediately, got fraction {fraction}"
        );
    }

    #[test]
    fn aspect_fit_size_preserves_aspect_inside_the_box() {
        // Height-capped square, width-capped landscape, height-capped tall.
        assert_size_close(
            aspect_fit_size(748.0, 440.0, 384, 384),
            egui::vec2(440.0, 440.0),
        );
        assert_size_close(
            aspect_fit_size(748.0, 440.0, 384, 192),
            egui::vec2(748.0, 374.0),
        );
        assert_size_close(
            aspect_fit_size(748.0, 440.0, 192, 384),
            egui::vec2(220.0, 440.0),
        );
    }

    #[test]
    fn aspect_fit_size_is_zero_for_degenerate_inputs() {
        for (width, height, img_w, img_h) in [
            (748.0, 440.0, 0, 384),
            (748.0, 440.0, 384, 0),
            (0.0, 440.0, 384, 384),
            (748.0, 0.0, 384, 384),
            (-10.0, 440.0, 384, 384),
            (748.0, -10.0, 384, 384),
            (f32::NAN, 440.0, 384, 384),
        ] {
            let size = aspect_fit_size(width, height, img_w, img_h);
            assert_eq!(
                size,
                egui::Vec2::ZERO,
                "input {width}x{height} {img_w}x{img_h}"
            );
            assert!(size.x.is_finite() && size.y.is_finite());
        }
    }

    #[test]
    fn split_badge_text_joins_label_and_dims() {
        assert_eq!(
            split_badge_text("Before", "2048×2048"),
            "Before · 2048×2048"
        );
        assert_eq!(split_badge_text("Before", ""), "Before");
        assert_eq!(split_badge_text("", "384×384"), "384×384");
        assert_eq!(split_badge_text("", ""), "");
    }
}
