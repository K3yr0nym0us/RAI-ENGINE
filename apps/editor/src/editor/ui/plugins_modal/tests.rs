use super::layout::{
    BANNER_ESTIMATED_HEIGHT, BANNER_GAP, CARD_GAP, CARD_INSTALL_WIDTH, CARD_WIDTH, OUTER_MARGIN_PX,
    card_width, card_widths_for_app,
};
use super::render::{
    ICON_SLOT_HEIGHT, TEXTURE_UPSCALE_DOWNLOAD_BYTES, TEXTURE_UPSCALE_INSTALLED_BYTES,
    coming_soon_card, format_mb_decimal, icon_font_size, plugin_card, plugin_title, render_window,
    texture_upscale_info_tooltip,
};
use super::*;
use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::plugins::CATALOG;
use egui_phosphor::regular as icons;
use serde_json::json;

fn nominal_widths(count: usize) -> Vec<f32> {
    vec![CARD_WIDTH; count]
}

#[test]
fn three_cards_fit_one_row_without_a_phantom_column() {
    // 24 de marco + 3 × 200 de tarjeta + 2 gaps de 8: sin la 4ª columna
    // fantasma del antiguo ancho fijo de 848 px.
    let layout = window_layout_for_content(&nominal_widths(3), false, 1920.0);
    assert_eq!(layout.columns, 3);
    assert_eq!(layout.rows, 1);
    assert_eq!(layout.width, 640.0);
}

#[test]
fn a_visible_message_grows_the_height_by_the_banner() {
    let plain = window_layout_for_content(&nominal_widths(3), false, 1920.0);
    let with_error = window_layout_for_content(&nominal_widths(3), true, 1920.0);
    assert_eq!(with_error.width, plain.width);
    assert_eq!(
        with_error.estimated_height - plain.estimated_height,
        BANNER_GAP + BANNER_ESTIMATED_HEIGHT
    );
    assert!(with_error.estimated_height > plain.estimated_height);
}

#[test]
fn zero_and_future_card_counts_derive_their_size() {
    let empty = window_layout_for_content(&[], false, 1920.0);
    assert_eq!(empty.columns, 0);
    assert_eq!(empty.rows, 0);
    assert_eq!(empty.width, 2.0 * OUTER_MARGIN_PX + CARD_WIDTH);

    // Pantalla ancha: máximo de 4 columnas y envoltura a una 2ª fila.
    let five = window_layout_for_content(&nominal_widths(5), false, 1920.0);
    assert_eq!(five.columns, 4);
    assert_eq!(five.rows, 2);
    assert_eq!(five.width, 848.0);

    // Pantalla estrecha: envuelve antes (3 columnas) aunque haya sitio
    // para el máximo en una pantalla típica.
    let five_narrow = window_layout_for_content(&nominal_widths(5), false, 700.0);
    assert_eq!(five_narrow.columns, 3);
    assert_eq!(five_narrow.rows, 2);
    assert_eq!(five_narrow.width, 640.0);

    let nine = window_layout_for_content(&nominal_widths(9), false, 1920.0);
    assert_eq!(nine.columns, 4);
    assert_eq!(nine.rows, 3);
}

#[test]
fn installing_widens_only_the_row_that_contains_it() {
    let plain = window_layout_for_content(&nominal_widths(3), false, 1920.0);
    let installing =
        window_layout_for_content(&[CARD_INSTALL_WIDTH, CARD_WIDTH, CARD_WIDTH], false, 1920.0);
    assert_eq!(
        installing.width - plain.width,
        CARD_INSTALL_WIDTH - CARD_WIDTH
    );
    assert_eq!(installing.columns, plain.columns);

    // Instalando en la 2ª fila (3 columnas en pantalla estrecha): la 1ª
    // fila (3 × 200) sigue mandando; la ventana no suma los 20 px.
    let second_row = window_layout_for_content(
        &[CARD_WIDTH, CARD_WIDTH, CARD_WIDTH, CARD_INSTALL_WIDTH],
        false,
        700.0,
    );
    assert_eq!(second_row.columns, 3);
    assert_eq!(second_row.rows, 2);
    assert_eq!(second_row.width, 640.0);
}

#[test]
fn texture_upscale_title_has_no_parenthesised_suffix() {
    let entry = CATALOG
        .iter()
        .find(|entry| entry.id == "texture-upscale")
        .expect("texture-upscale catalog entry");
    assert_eq!(plugin_title(entry, Locale::default()), "AI Texture Upscale");
    assert!(!entry.name.contains('('));
}

#[test]
fn texture_upscale_info_tooltip_states_ai_and_measured_sizes() {
    let tooltip = texture_upscale_info_tooltip(Locale::parse("en"));
    // What it does + which AI it is.
    assert!(tooltip.contains("Real-ESRGAN (ncnn-Vulkan)"), "{tooltip}");
    assert!(tooltip.contains("realesr-animevideov3"), "{tooltip}");
    // Measured from the real v0.0.1 ZIP: 3 834 061 B download,
    // 8 822 754 B installed (decimal MB, same basis as the badge).
    assert_eq!(format_mb_decimal(TEXTURE_UPSCALE_DOWNLOAD_BYTES), "~4 MB");
    assert_eq!(format_mb_decimal(TEXTURE_UPSCALE_INSTALLED_BYTES), "~9 MB");
    assert!(tooltip.contains("~4 MB"), "{tooltip}");
    assert!(tooltip.contains("~9 MB"), "{tooltip}");
    // Multiline capsule (four blocks separated by blank lines).
    assert_eq!(tooltip.split("\n\n").count(), 4);
}

#[test]
fn card_count_tracks_the_catalog_plus_placeholders() {
    assert_eq!(card_count(), CATALOG.len() + PLACEHOLDER_CARD_COUNT);
    assert_eq!(card_count(), visible_cards().len());
    // Y el layout de la app real no deja columna hueca: el ancho es el de
    // la fila pintada (suma de `card_width` de las tarjetas visibles).
    let app = EditorApp::new(crate::editor::cli::Cli::default());
    let layout = layout_for_app(&app, 1920.0);
    assert_eq!(layout.columns, card_count());
    assert_eq!(layout.rows, 1);
    let painted_row: f32 = visible_cards()
        .iter()
        .map(|card| card_width(&app, card))
        .sum::<f32>()
        + CARD_GAP * (card_count() - 1) as f32;
    assert_eq!(layout.width, 2.0 * OUTER_MARGIN_PX + painted_row);
}

#[test]
fn sizing_uses_the_painted_cards_in_representative_states() {
    // La lista visible es el catálogo completo + placeholders (el primero
    // con título): es la misma que pinta `show_in_window`.
    let cards = visible_cards();
    assert_eq!(cards.len(), CATALOG.len() + PLACEHOLDER_CARD_COUNT);
    assert_eq!(cards[CATALOG.len()], PluginsCard::ComingSoonTitled);
    assert!(
        cards[CATALOG.len() + 1..]
            .iter()
            .all(|card| *card == PluginsCard::ComingSoonUntitled)
    );

    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let plain = layout_for_app(&app, 1920.0);

    // Instalando una card del catálogo: su fila se ensancha (220 px) y la
    // ventana sigue en el acto; columnas/filas no cambian.
    app.plugins_modal.busy_id = Some("texture-upscale".to_string());
    let installing = layout_for_app(&app, 1920.0);
    assert_eq!(
        installing.width - plain.width,
        CARD_INSTALL_WIDTH - CARD_WIDTH
    );
    assert_eq!(installing.columns, plain.columns);
    assert_eq!(installing.rows, plain.rows);

    // Mensaje visible: el ancho no se toca; solo crece el alto estimado.
    app.plugins_modal.busy_id = None;
    app.plugins_modal.error = Some("invalid plugin.json".to_string());
    let with_error = layout_for_app(&app, 1920.0);
    assert_eq!(with_error.width, plain.width);
    assert_eq!(
        with_error.estimated_height - plain.estimated_height,
        BANNER_GAP + BANNER_ESTIMATED_HEIGHT
    );
}

#[test]
fn flex_layout_wraps_from_the_current_inner_width() {
    // (a) Ancho auto para 4 en fila (848): la 5ª envuelve, la 9ª también.
    let five = window_layout_for_inner_width(&nominal_widths(5), false, 848.0);
    assert_eq!((five.columns, five.rows), (4, 2));
    let nine = window_layout_for_inner_width(&nominal_widths(9), false, 848.0);
    assert_eq!((nine.columns, nine.rows), (4, 3));

    // (b) Estrechar la ventana baja columnas y sube filas sin recorte:
    // el ancho de la fila pintada nunca supera el interior disponible.
    for (inner, columns, rows) in [(640.0, 3, 2), (432.0, 2, 2), (224.0, 1, 4)] {
        let layout = window_layout_for_inner_width(&nominal_widths(4), false, inner);
        assert_eq!(
            (layout.columns, layout.rows),
            (columns, rows),
            "inner {inner}"
        );
        assert!(
            layout.width <= inner,
            "fila recortada: {} > {inner}",
            layout.width
        );
    }

    // (c) Al volver a ensanchar, regresa a 4 en fila.
    let wide_again = window_layout_for_inner_width(&nominal_widths(4), false, 848.0);
    assert_eq!((wide_again.columns, wide_again.rows), (4, 1));

    // (d) Flex con una card instalando (220) en un ancho justo para 4×200:
    // su fila no cabe (844 > 824), así que baja a 3 columnas sin recorte;
    // en auto-fit sigue mandando su fila (test anterior).
    let installing = window_layout_for_inner_width(
        &[CARD_INSTALL_WIDTH, CARD_WIDTH, CARD_WIDTH, CARD_WIDTH],
        false,
        848.0,
    );
    assert_eq!((installing.columns, installing.rows), (3, 2));
    assert!(installing.width <= 848.0);
}

/// Regression (headless harness): catalog icons must paint the same
/// ink height and installed cards the same natural height, so no card
/// shows a larger icon→title gap or empty space under its buttons.
/// Measured before the fix: ink GLOBE 72 vs IMAGE 61 vs ROBOT 75 px
/// at 88 pt; natural heights world-gen 252 vs texture-upscale 304 px
/// (title row in `horizontal_centered` inflated the texture card).
#[test]
fn catalog_icons_ink_and_installed_card_heights_match() {
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let mut ink_heights: Vec<(&str, f32)> = Vec::new();
    for _frame in 0..3 {
        ink_heights.clear();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.label("warmup");
            for (name, glyph, id) in [
                ("GLOBE", icons::GLOBE, "world-gen"),
                ("IMAGE", icons::IMAGE, "texture-upscale"),
                ("ROBOT", icons::ROBOT, "other"),
            ] {
                let layout = ui.painter().layout_no_wrap(
                    glyph.to_string(),
                    egui::FontId::proportional(icon_font_size(id)),
                    egui::Color32::WHITE,
                );
                ink_heights.push((name, layout.rows[0].glyphs[0].uv_rect.size.y));
            }
        });
        output.textures_delta.clear();
    }
    let min_ink = ink_heights.iter().map(|(_, h)| *h).fold(f32::MAX, f32::min);
    let max_ink = ink_heights.iter().map(|(_, h)| *h).fold(f32::MIN, f32::max);
    assert!(
        max_ink - min_ink <= 3.0,
        "calibrated ink heights must match within 3px: {ink_heights:?}"
    );

    // Natural card heights in fresh contexts (no order artifacts).
    let mut heights = Vec::new();
    for id in ["world-gen", "texture-upscale"] {
        let fresh = egui::Context::default();
        crate::editor::theme::apply(&fresh);
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.plugins_modal.plugins = crate::editor::plugins::PluginsState::from_value(
            &json!({ "installed": { "world-gen": {}, "texture-upscale": {} }, "enabled": [] }),
        );
        let mut h = 0.0;
        for _ in 0..3 {
            let mut out = fresh.run_ui(Default::default(), |ui| {
                ui.vertical(|ui| {
                    let entry = CATALOG.iter().find(|e| e.id == id).expect("entry");
                    let top = ui.cursor().top();
                    plugin_card(ui, &mut app, entry, 0.0);
                    h = ui.cursor().top() - top;
                });
            });
            out.textures_delta.clear();
        }
        heights.push((id, h));
    }
    // Coming-soon card in the same row: measured for the report (the
    // row height is the max; installed cards must not sit far below it).
    let fresh = egui::Context::default();
    crate::editor::theme::apply(&fresh);
    let mut coming_soon_h = 0.0;
    for _ in 0..3 {
        let mut out = fresh.run_ui(Default::default(), |ui| {
            ui.vertical(|ui| {
                let top = ui.cursor().top();
                coming_soon_card(ui, Locale::default(), Some("2D frame generation AI"), 0.0);
                coming_soon_h = ui.cursor().top() - top;
            });
        });
        out.textures_delta.clear();
    }
    let diff = (heights[0].1 - heights[1].1).abs();
    assert!(
        diff <= 2.0,
        "installed card heights must match within 2px: {heights:?} coming_soon={coming_soon_h}"
    );
    eprintln!("coming_soon_h={coming_soon_h:.1}");
    eprintln!("measured ink={ink_heights:?} card_heights={heights:?} slot_h={ICON_SLOT_HEIGHT}");
}

fn painted_texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => out.push((
            text.galley.text().to_string(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| painted_texts(s, out)),
        _ => {}
    }
}

/// Paints the real window at the width its layout asks for and checks the
/// geometry: the estimate alone never noticed a row wider than the window.
fn assert_cards_fit(app: &mut EditorApp, max_width: f32, pixels_per_point: f32, case: &str) {
    let layout = layout_for_app(app, max_width);
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    ctx.set_pixels_per_point(pixels_per_point);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(layout.width, 2000.0),
        )),
        ..Default::default()
    };
    let mut rects = Vec::new();
    let mut texts = Vec::new();
    for _ in 0..4 {
        let mut output = ctx.run_ui(input.clone(), |ui| {
            rects = render_window(ui, app, layout).1;
        });
        texts.clear();
        for clipped in &output.shapes {
            painted_texts(&clipped.shape, &mut texts);
        }
        output.textures_delta.clear();
    }

    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
    let widths = card_widths_for_app(app);
    assert_eq!(rects.len(), widths.len(), "{case}");
    for (rect, width) in rects.iter().zip(&widths) {
        assert!(near(rect.width(), *width), "{case}: {rect:?} vs {width}");
        assert!(near(rect.height(), rects[0].height()), "{case}: {rects:?}");
    }
    for row in rects.chunks(layout.columns) {
        let (left, right) = (row[0].left(), layout.width - row[row.len() - 1].right());
        assert!(left >= OUTER_MARGIN_PX - 1.0, "{case}: cut {row:?}");
        assert!(near(left, right), "{case}: margins {left} {right}");
        for pair in row.windows(2) {
            let gap = pair[1].left() - pair[0].right();
            assert!(near(gap, CARD_GAP), "{case}: gap {gap}");
        }
    }

    // Version and "Coming soon" badges share one line inside their cards.
    let soon = crate::editor::i18n::tr(app.cli.locale, "Coming soon");
    let tops: Vec<f32> = texts
        .iter()
        .filter(|(text, _)| {
            text == soon || CATALOG.iter().any(|e| *text == format!("v{}", e.version))
        })
        .map(|(text, badge)| {
            let card = rects
                .iter()
                .find(|card| card.contains(badge.center()))
                .expect("badge inside a card");
            if text == soon {
                assert!(near(badge.center().x, card.center().x), "{case}");
            }
            badge.top() - card.top()
        })
        .collect();
    assert_eq!(tops.len(), rects.len(), "{case}: {texts:?}");
    assert!(
        tops.iter().all(|top| near(*top, tops[0])),
        "{case}: {tops:?}"
    );
}

#[test]
fn painted_cards_fit_the_window_in_every_locale_state_and_scale() {
    let installed = crate::editor::plugins::PluginsState::from_value(
        &json!({ "installed": { "world-gen": {}, "texture-upscale": {} }, "enabled": [] }),
    );
    for locale in ["en", "es", "de", "ja", "pt-BR", "zh-Hans"] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            // Full width and two editors too narrow for one row.
            for max_width in [1920.0, 500.0, 240.0] {
                let mut app = EditorApp::new(crate::editor::cli::Cli::default());
                app.cli.locale = Locale::parse(locale);
                let case = format!("{locale} x{scale} max {max_width}");
                assert_cards_fit(&mut app, max_width, scale, &format!("{case} not installed"));

                app.plugins_modal.plugins = installed.clone();
                assert_cards_fit(&mut app, max_width, scale, &format!("{case} installed"));

                app.plugins_modal.plugins = Default::default();
                for entry in CATALOG {
                    for phase in ["preparing", "artifact", "extracting"] {
                        app.plugins_modal.busy_id = Some(entry.id.to_string());
                        app.plugins_modal.progress =
                            Some(crate::editor::plugins::DownloadProgress {
                                plugin_id: entry.id.to_string(),
                                phase: phase.to_string(),
                                overall_percent: 47,
                                bytes_received: 1_234_567_890,
                                bytes_total: 2_345_678_901,
                            });
                        let case = format!("{case} {} {phase}", entry.id);
                        assert_cards_fit(&mut app, max_width, scale, &case);
                    }
                }
            }
        }
    }
}
