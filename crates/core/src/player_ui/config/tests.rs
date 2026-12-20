use super::*;
use crate::i18n::TextValue;

fn button_with_states() -> PlayerUiButton {
    PlayerUiButton {
        id: 1,
        key: "play".to_string(),
        visible: true,
        script_rhai: String::new(),
        shape_type: "rect".to_string(),
        round: 4.0,
        background_color: [0.0, 0.0, 0.0, 1.0],
        texture_path: None,
        transparency_background: 0.5,
        text: TextValue::literal("Play"),
        text_color: [1.0, 1.0, 1.0, 1.0],
        transparency_text: 1.0,
        hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
        pressed_background_color: Some([0.5, 0.6, 0.7, 0.8]),
        hover_text_color: Some([0.9, 0.8, 0.7, 0.6]),
        pressed_text_color: None,
        font_path: String::new(),
        font_name: String::new(),
        font_size: DEFAULT_BUTTON_FONT_SIZE,
        padding_x: DEFAULT_BUTTON_PADDING,
        padding_y: DEFAULT_BUTTON_PADDING,
        border_color: [0.25, 0.52, 0.92, 1.0],
        border_weight: 1.4,
        center_x: 0.0,
        center_y: 0.0,
        width: 0.36,
        height: 0.09,
        source_aspect: 4.0,
        z_index: 0,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

#[test]
fn button_size_ndc_for_text_adds_padding_per_axis() {
    // Viewport 1920x1080: texto 100x20 px actuales, padding_x=10 y
    // padding_y=5 (px a 1080p, distintos por eje). Horizontal escala a
    // 10·(1920/1080)=17.78 px actuales → 135.56 px → NDC 135.56·2/1920.
    // Vertical escala ×(1080/1080)=1 → 20+2·5=30 px → 30·2/1080.
    let (w, h) = button_size_ndc_for_text(100.0, 20.0, 10.0, 5.0, 1920.0, 1080.0);
    let expect_w = (100.0 + 2.0 * 10.0 * (1920.0 / 1080.0)) * 2.0 / 1920.0;
    let expect_h = 30.0 * 2.0 / 1080.0;
    assert!((w - expect_w).abs() < 1e-6, "w={w} expect={expect_w}");
    assert!((h - expect_h).abs() < 1e-6, "h={h} expect={expect_h}");
    // El padding horizontal efectivo ya no es el isotrópico 1080p.
    assert!((w - 120.0 * 2.0 / 1080.0).abs() > 1e-3);
    // Sin padding el mínimo es el propio texto; un texto enorme no
    // supera la pantalla en NDC.
    let (w, h) = button_size_ndc_for_text(10_000.0, 10_000.0, 0.0, 0.0, 1920.0, 1080.0);
    assert_eq!((w, h), (2.0, 2.0));
}

#[test]
fn fit_to_content_grows_and_shrinks_around_a_fixed_center() {
    let mut button = button_with_states();
    button.center_x = 0.2;
    button.center_y = -0.1;
    button.width = 0.10;
    button.height = 0.05;
    button.padding_x = 10.0;
    button.padding_y = 6.0;
    button.fit_to_content(100.0, 20.0, 1920.0, 1080.0);
    let (need_w, need_h) = button_size_ndc_for_text(100.0, 20.0, 10.0, 6.0, 1920.0, 1080.0);
    assert!((button.width - need_w).abs() < 1e-6);
    assert!((button.height - need_h).abs() < 1e-6);
    // Centro fijo: el ajuste es simétrico en ambos ejes.
    assert_eq!((button.center_x, button.center_y), (0.2, -0.1));
    // `source_aspect_from_ndc_rect` pondera por el aspecto del viewport.
    let expected = (need_w * 1920.0 / (need_h * 1080.0)).max(0.01);
    assert!((button.source_aspect - expected).abs() < 1e-4);

    // Bajar texto/padding encoge el rect al nuevo contenido (mismo centro).
    button.padding_x = 2.0;
    button.padding_y = 1.0;
    button.fit_to_content(20.0, 10.0, 1920.0, 1080.0);
    let (need_w, need_h) = button_size_ndc_for_text(20.0, 10.0, 2.0, 1.0, 1920.0, 1080.0);
    assert!((button.width - need_w).abs() < 1e-6);
    assert!((button.height - need_h).abs() < 1e-6);
    assert!(button.width < 0.10 && button.height < 0.05);
    assert_eq!((button.center_x, button.center_y), (0.2, -0.1));
}

#[test]
fn quantize_range_value_clamps_and_snaps_to_step() {
    assert_eq!(quantize_range_value(42.4, 0.0, 100.0, 1.0), 42.0);
    assert_eq!(quantize_range_value(42.6, 0.0, 100.0, 5.0), 45.0);
    assert_eq!(quantize_range_value(-5.0, 0.0, 100.0, 1.0), 0.0);
    assert_eq!(quantize_range_value(500.0, 0.0, 100.0, 1.0), 100.0);
    // Paso no positivo = continuo dentro del rango.
    assert_eq!(quantize_range_value(42.4, 0.0, 100.0, 0.0), 42.4);
    // min/max invertidos se normalizan.
    assert_eq!(quantize_range_value(42.4, 100.0, 0.0, 0.0), 42.4);
}

#[test]
fn radio_height_grows_with_option_count() {
    let one = radio_group_height_ndc(1, 20.0, 10.0);
    let three = radio_group_height_ndc(3, 20.0, 10.0);
    assert!((three - 3.0 * one).abs() < 1e-6, "{one} -> {three}");
    // Sin opciones cuenta como una fila (nunca altura cero).
    assert_eq!(radio_group_height_ndc(0, 20.0, 10.0), one);
}

#[test]
fn point_in_hud_rect_includes_borders() {
    let rect = UiHudRect {
        center_x: 0.0,
        center_y: 0.0,
        width: 0.4,
        height: 0.2,
    };
    assert!(point_in_hud_rect(rect, 0.2, 0.1));
    assert!(point_in_hud_rect(rect, -0.2, -0.1));
    assert!(!point_in_hud_rect(rect, 0.21, 0.0));
    assert!(!point_in_hud_rect(rect, 0.0, -0.11));
}

// Physical px size of an NDC rect at a viewport (half-size per axis).
fn px_size(width_ndc: f32, height_ndc: f32, vw: f32, vh: f32) -> (f32, f32) {
    (width_ndc * vw * 0.5, height_ndc * vh * 0.5)
}

#[test]
fn aspect_helpers_measure_physical_ratio_and_preserve_it_across_viewports() {
    // Square at the reference viewport: 96x96 px.
    let (w, h) = (0.1_f32, 0.1_f32 * 1920.0 / 1080.0);
    let aspect = source_aspect_from_ndc_rect(w, h, 1920.0, 1080.0);
    assert!((aspect - 1.0).abs() < 1e-6, "square aspect {aspect}");
    // Syncing to a vertical viewport keeps it square (and smaller).
    let synced_h = ndc_height_for_width(w, aspect, 800.0, 1000.0);
    let (sw, sh) = px_size(w, synced_h, 800.0, 1000.0);
    assert!((sw - sh).abs() < 1e-4, "square at 800x1000: {sw}x{sh}");
    assert!(sw < 96.0 && sh < 96.0);
    // Back at the reference the original height is restored exactly.
    let restored = ndc_height_for_width(w, aspect, 1920.0, 1080.0);
    assert!((restored - h).abs() < 1e-6, "restored {restored} != {h}");
    // A 2:1 rect keeps its ratio in both directions.
    let (w2, h2) = (0.2_f32, 0.1_f32 * 1920.0 / 1080.0);
    let aspect2 = source_aspect_from_ndc_rect(w2, h2, 1920.0, 1080.0);
    assert!((aspect2 - 2.0).abs() < 1e-6, "2:1 aspect {aspect2}");
    let synced2 = ndc_height_for_width(w2, aspect2, 800.0, 1000.0);
    let (sw2, sh2) = px_size(w2, synced2, 800.0, 1000.0);
    assert!(
        (sw2 / sh2 - 2.0).abs() < 1e-4,
        "2:1 at 800x1000: {sw2}x{sh2}"
    );
    let restored2 = ndc_height_for_width(w2, aspect2, 1920.0, 1080.0);
    assert!(
        (restored2 - h2).abs() < 1e-6,
        "restored2 {restored2} != {h2}"
    );
}

fn square_text_box() -> PlayerUiTextBox {
    let (width, height) = (0.1_f32, 0.1_f32 * 1920.0 / 1080.0);
    PlayerUiTextBox {
        id: 1,
        font_path: String::new(),
        font_name: String::new(),
        text: TextValue::literal("Title"),
        text_color: [1.0, 1.0, 1.0, 1.0],
        font_size: 20.0,
        center_x: 0.0,
        center_y: 0.0,
        width,
        height,
        source_aspect: source_aspect_from_ndc_rect(
            width,
            height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index: 0,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

#[test]
fn every_rect_type_keeps_physical_shape_and_restores_without_drift() {
    // Square at reference -> effective rect square at 800x1000 and at
    // 2560x1080; computing it twice is identical and the authored
    // model is never mutated (no drift by construction). The second
    // macro argument is kept for call-site symmetry and ignored.
    macro_rules! check_square {
        ($make:expr, $sync:expr) => {{
            let element = $make;
            let authored = element.ui_hud_rect();
            for (vw, vh) in [(800.0_f32, 1000.0_f32), (2560.0, 1080.0)] {
                let eff = effective_hud_rect(authored, vw, vh);
                let eff_again = effective_hud_rect(authored, vw, vh);
                assert_eq!(
                    (eff.center_y, eff.height),
                    (eff_again.center_y, eff_again.height),
                    "effective rect not repeatable at {vw}x{vh}"
                );
                let (sw, sh) = px_size(eff.width, eff.height, vw, vh);
                assert!((sw - sh).abs() < 1e-4, "square at {vw}x{vh}: {sw}x{sh}");
                let (fx, fy) = hud_layout_factors(vw, vh);
                assert_eq!(eff.width, authored.width * fx);
                assert_eq!(eff.center_x, authored.center_x * fx);
                assert_eq!(eff.center_y, authored.center_y * fy);
            }
            let back = effective_hud_rect(authored, 1920.0, 1080.0);
            assert!(
                (back.height - authored.height).abs() < 1e-6,
                "restore drift"
            );
            assert!((back.center_y - authored.center_y).abs() < 1e-6);
            // Authored model untouched by rendering computations.
            assert_eq!(element.ui_hud_rect().height, authored.height);
            assert_eq!(element.ui_hud_rect().center_y, authored.center_y);
        }};
    }

    let square_aspect = 1.0_f32;
    let (sw, sh) = (0.1_f32, 0.1_f32 * 1920.0 / 1080.0);
    check_square!(
        {
            let mut b = button_with_states();
            b.width = sw;
            b.height = sh;
            b.source_aspect = square_aspect;
            b
        },
        PlayerUiButton::sync_height_for_viewport
    );
    check_square!(square_text_box(), PlayerUiTextBox::sync_height_for_viewport);
    check_square!(
        {
            let mut bar = life_bar(100.0, 100.0);
            bar.width = sw;
            bar.height = sh;
            bar.source_aspect = square_aspect;
            bar
        },
        PlayerUiLifeBar::sync_height_for_viewport
    );
    check_square!(
        PlayerUiTextInput {
            id: 1,
            key: "in".to_string(),
            visible: true,
            text: TextValue::literal(""),
            placeholder: "Text".to_string(),
            max_length: 0,
            read_only: false,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 20.0,
            padding_x: 8.0,
            padding_y: 8.0,
            center_x: 0.0,
            center_y: 0.0,
            width: sw,
            height: sh,
            source_aspect: square_aspect,
            z_index: 0,
            locked: false,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: crate::player_ui::HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        },
        PlayerUiTextInput::sync_height_for_viewport
    );
    check_square!(
        PlayerUiRange {
            id: 1,
            key: "range".to_string(),
            visible: true,
            value: 0.0,
            min: 0.0,
            max: 100.0,
            step: 1.0,
            center_x: 0.0,
            center_y: 0.0,
            width: sw,
            height: sh,
            source_aspect: square_aspect,
            z_index: 0,
            locked: false,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: crate::player_ui::HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        },
        PlayerUiRange::sync_height_for_viewport
    );
    check_square!(
        PlayerUiSelect {
            id: 1,
            key: "select".to_string(),
            visible: true,
            options: vec!["A".to_string()],
            selected: 0,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 20.0,
            padding_x: 8.0,
            padding_y: 8.0,
            center_x: 0.0,
            center_y: 0.0,
            width: sw,
            height: sh,
            source_aspect: square_aspect,
            z_index: 0,
            locked: false,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: crate::player_ui::HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        },
        PlayerUiSelect::sync_height_for_viewport
    );
    check_square!(
        PlayerUiRadioGroup {
            id: 1,
            key: "radio".to_string(),
            visible: true,
            options: vec!["A".to_string()],
            selected: 0,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 20.0,
            padding_x: 8.0,
            padding_y: 8.0,
            center_x: 0.0,
            center_y: 0.0,
            width: sw,
            height: sh,
            source_aspect: square_aspect,
            z_index: 0,
            locked: false,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: crate::player_ui::HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        },
        PlayerUiRadioGroup::sync_height_for_viewport
    );
    check_square!(
        {
            let mut img = PlayerUiImage {
                id: 1,
                image_path: String::new(),
                image_name: String::new(),
                center_x: 0.0,
                center_y: 0.0,
                width: sw,
                height: sh,
                source_aspect: square_aspect,
                z_index: 0,
                locked: false,
                animation: crate::player_ui::HudElementAnimation::None,
                animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
                animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
                animation_loop: false,
                exit_animation: crate::player_ui::HudElementAnimation::None,
                exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
                exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
                exit_animation_loop: false,
            };
            img.source_aspect = square_aspect;
            img
        },
        PlayerUiImage::sync_height_for_viewport
    );
}

#[test]
fn object_effective_vertices_preserve_square_bbox_and_layout() {
    // Square bbox at reference (0.1 NDC wide, 0.1*1920/1080 tall),
    // centred off-origin so the centre scaling is exercised.
    let half_h = 0.1_f32 * 1920.0 / 1080.0 * 0.5;
    let center = [0.2_f32, -0.1_f32];
    let vertices = vec![
        [center[0] - 0.05, center[1] - half_h],
        [center[0] + 0.05, center[1] - half_h],
        [center[0] + 0.05, center[1] + half_h],
        [center[0] - 0.05, center[1] + half_h],
    ];
    let object = PlayerUiObject {
        id: 1,
        source_aspect: PlayerUiObject::source_aspect_for_vertices(
            &vertices,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        vertices: vertices.clone(),
        fill_color: [1.0, 1.0, 1.0, 1.0],
        texture_path: None,
        z_index: 0,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    };
    assert!((object.source_aspect - 1.0).abs() < 1e-6);
    // Effective vertices at a vertical viewport: square bbox in px,
    // both axes through the uniform layout factors about screen centre
    // (so the bbox centre moves with the layout, not fixed).
    let eff = object.effective_vertices(800.0, 1000.0);
    let eff_bbox = vertices_bbox(&eff).unwrap();
    let (bw, bh) = px_size(eff_bbox.width, eff_bbox.height, 800.0, 1000.0);
    assert!((bw - bh).abs() < 1e-4, "square bbox at 800x1000: {bw}x{bh}");
    let (fx, fy) = hud_layout_factors(800.0, 1000.0);
    for (before, after) in vertices.iter().zip(&eff) {
        assert!((before[0] * fx - after[0]).abs() < 1e-7);
        assert!((before[1] * fy - after[1]).abs() < 1e-7);
    }
    assert!((eff_bbox.center_y - center[1] * fy).abs() < 1e-6);
    assert!((eff_bbox.center_x - center[0] * fx).abs() < 1e-6);
    // Pure function of the authored model: repeatable, and back at the
    // reference the authored vertices come out exactly. The model
    // itself is never mutated.
    assert_eq!(object.effective_vertices(800.0, 1000.0), eff);
    assert_eq!(object.effective_vertices(1920.0, 1080.0), vertices);
    assert_eq!(object.vertices, vertices);
    // A 2:1 authored bbox keeps its ratio across viewports too.
    let wide_vertices = vec![
        [center[0] - 0.1, center[1] - half_h],
        [center[0] + 0.1, center[1] - half_h],
        [center[0] + 0.1, center[1] + half_h],
        [center[0] - 0.1, center[1] + half_h],
    ];
    let wide = PlayerUiObject {
        source_aspect: PlayerUiObject::source_aspect_for_vertices(
            &wide_vertices,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        vertices: wide_vertices,
        ..object
    };
    assert!((wide.source_aspect - 2.0).abs() < 1e-6);
    let wide_eff = wide.effective_vertices(2560.0, 1080.0);
    let wide_bbox = vertices_bbox(&wide_eff).unwrap();
    let (bw, bh) = px_size(wide_bbox.width, wide_bbox.height, 2560.0, 1080.0);
    assert!(
        (bw / bh - 2.0).abs() < 1e-4,
        "2:1 bbox at 2560x1080: {bw}x{bh}"
    );
}

#[test]
fn inventory_layout_keeps_gaps_and_containment_at_any_aspect() {
    // Regression: scaling only heights (centres fixed) ate the 12 px
    // vertical gap on wide viewports (overlap at >= ~2.07:1) and
    // overflowed the panel on tall ones; scaling Y alone pushed edge
    // elements out of deformed embedded rects. With the uniform
    // layout scale every physical distance scales by s.
    let (buttons, texts) = crate::player_ui::inventory_hud_elements(500);
    let authored = |key: &str| buttons.iter().find(|b| b.key == key).unwrap().ui_hud_rect();
    let title_authored = texts[0].ui_hud_rect();
    for (vw, vh) in [
        (1920.0_f32, 1080.0_f32),
        (2560.0, 1080.0),
        (1890.0, 888.0),
        (3440.0, 1440.0),
        (1280.0, 960.0),
        (800.0, 1000.0),
    ] {
        let sx = hud_layout_scale(vw, vh);
        let panel = effective_hud_rect(authored("inventory_panel"), vw, vh);
        let to_px_y = |ndc: f32| ndc * vh * 0.5;
        let (py0, py1) = (
            panel.center_y - panel.height * 0.5,
            panel.center_y + panel.height * 0.5,
        );
        // (a) Every slot stays square in physical px.
        let mut rows: Vec<f32> = Vec::new();
        let mut cols: Vec<f32> = Vec::new();
        for slot in buttons.iter().filter(|b| b.key.starts_with("slot_")) {
            let eff = effective_hud_rect(slot.ui_hud_rect(), vw, vh);
            let (sw, sh) = px_size(eff.width, eff.height, vw, vh);
            assert!((sw - sh).abs() < 1e-3, "{vw}x{vh} {}: {sw}x{sh}", slot.key);
            assert!(
                (sw - 72.0 * sx).abs() < 1e-3,
                "{vw}x{vh} {}: {sw}px",
                slot.key
            );
            rows.push(eff.center_y);
            cols.push(eff.center_x);
            // (c) Containment inside the panel, with measurable air.
            assert!(
                eff.center_y + eff.height * 0.5 < py1 && eff.center_y - eff.height * 0.5 > py0,
                "{vw}x{vh} {} fuera del panel",
                slot.key
            );
        }
        // (b) Vertical and horizontal gaps: design 12 px scaled by sx,
        // never touching or overlapping.
        let distinct = |values: &mut Vec<f32>| {
            values.sort_by(|a, b| a.total_cmp(b));
            values.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            values.clone()
        };
        let row_centers = distinct(&mut rows);
        let col_centers = distinct(&mut cols);
        assert_eq!(row_centers.len(), 4);
        assert_eq!(col_centers.len(), 5);
        let slot_h_px = px_size(
            authored("slot_1").width,
            effective_hud_rect(authored("slot_1"), vw, vh).height,
            vw,
            vh,
        )
        .1;
        for pair in row_centers.windows(2) {
            let gap_px = to_px_y(pair[1] - pair[0]) - slot_h_px;
            assert!(
                gap_px > 0.0 && (gap_px - 12.0 * sx).abs() < 1e-3,
                "{vw}x{vh}: gap vertical {gap_px} px (esperado {})",
                12.0 * sx
            );
        }
        let slot_w_px = effective_hud_rect(authored("slot_1"), vw, vh).width * vw * 0.5;
        for pair in col_centers.windows(2) {
            let gap_px = (pair[1] - pair[0]) * vw * 0.5 - slot_w_px;
            assert!(
                gap_px > 0.0 && (gap_px - 12.0 * sx).abs() < 1e-3,
                "{vw}x{vh}: gap horizontal {gap_px} px"
            );
        }
        // (c) Air inside the panel: bottom air is the declared
        // `INVENTORY_PANEL_PADDING_BOTTOM_PX` scaled; the title stays
        // inside under the top air.
        // Row centres sorted ascending: [0] is the bottom row, [3] the top.
        let top_row_top =
            row_centers[3] + effective_hud_rect(authored("slot_1"), vw, vh).height * 0.5;
        let bottom_row_bottom =
            row_centers[0] - effective_hud_rect(authored("slot_20"), vw, vh).height * 0.5;
        let bottom_air = to_px_y(bottom_row_bottom - py0);
        assert!(
            (bottom_air - crate::player_ui::INVENTORY_PANEL_PADDING_BOTTOM_PX * sx).abs() < 1e-3,
            "{vw}x{vh}: aire inferior {bottom_air} px"
        );
        assert!(
            to_px_y(py1 - top_row_top) > 0.0,
            "{vw}x{vh}: sin aire superior"
        );
        let title = effective_hud_rect(title_authored, vw, vh);
        assert!(
            title.center_y + title.height * 0.5 < py1 && title.center_y - title.height * 0.5 > py0,
            "{vw}x{vh}: título fuera del panel"
        );
        // (d) Idempotence/restore: effective is pure over the authored
        // model; at the reference it reproduces the authored rects.
        let panel_ref = effective_hud_rect(authored("inventory_panel"), 1920.0, 1080.0);
        assert!((panel_ref.height - authored("inventory_panel").height).abs() < 1e-6);
        assert!((panel_ref.center_y - authored("inventory_panel").center_y).abs() < 1e-6);
    }
}

#[test]
fn edge_elements_stay_inside_and_drag_inverse_is_exact_at_deformed_aspects() {
    // Default LifeBar authored rect (24 px reference margins, 0.36x0.09)
    // and the belt's bottom row: both must stay inside the viewport
    // with positive air at every aspect, including the deformed
    // embedded rect from the editor (1890x888).
    let life_bar_authored = UiHudRect {
        center_x: -0.795,
        center_y: 0.910_556,
        width: 0.36,
        height: 0.09,
    };
    let (belt_buttons, _belt_texts) = crate::player_ui::belt_hud_elements(1);
    let belt_authored = belt_buttons[0].ui_hud_rect();
    for (vw, vh) in [
        (1920.0_f32, 1080.0_f32),
        (2560.0, 1080.0),
        (1890.0, 888.0),
        (800.0, 600.0),
        (800.0, 1000.0),
    ] {
        let s = hud_layout_scale(vw, vh);
        let life = effective_hud_rect(life_bar_authored, vw, vh);
        let life_top = life.center_y + life.height * 0.5;
        assert!(life_top < 1.0, "{vw}x{vh}: LifeBar top {life_top} fuera");
        let top_air_px = (1.0 - life_top) * vh * 0.5;
        // Authored 24 px air scaled by s, plus half the letterbox slack.
        let expected_top_air = 24.0 * s + (vh - HUD_REFERENCE_HEIGHT_PX * s) * 0.5;
        assert!(
            (top_air_px - expected_top_air).abs() < 1e-3,
            "{vw}x{vh}: aire superior LifeBar {top_air_px} px"
        );
        assert!(life.center_x - life.width * 0.5 >= -1.0);

        let belt = effective_hud_rect(belt_authored, vw, vh);
        let belt_bottom = belt.center_y - belt.height * 0.5;
        assert!(
            belt_bottom > -1.0,
            "{vw}x{vh}: cinturón bottom {belt_bottom} fuera"
        );
        let bottom_air_px = (belt_bottom + 1.0) * vh * 0.5;
        let expected_bottom_air = 24.0 * s + (vh - HUD_REFERENCE_HEIGHT_PX * s) * 0.5;
        assert!(
            (bottom_air_px - expected_bottom_air).abs() < 1e-3,
            "{vw}x{vh}: aire inferior cinturón {bottom_air_px} px"
        );

        // Drag inverse: the rendered centre of an element converts
        // back (rendered px -> NDC -> authored) to its authored centre.
        let rendered_center = [life.center_x, life.center_y];
        let px = (rendered_center[0] + 1.0) * 0.5 * vw;
        let py = (1.0 - rendered_center[1]) * 0.5 * vh;
        let rendered_ndc = crate::player_ui::viewport::pixel_to_ndc(vw, vh, px, py);
        let authored_point = rendered_to_authored_ndc(rendered_ndc, vw, vh);
        assert!(
            (authored_point[0] - life_bar_authored.center_x).abs() < 1e-5
                && (authored_point[1] - life_bar_authored.center_y).abs() < 1e-5,
            "{vw}x{vh}: inversa {authored_point:?} != centro autorado"
        );
    }
}

fn life_bar(max_health: f32, current_health: f32) -> PlayerUiLifeBar {
    PlayerUiLifeBar {
        id: 1,
        key: "life_1".to_string(),
        visible: true,
        script_rhai: String::new(),
        active: false,
        max_health,
        current_health,
        show_text: true,
        background_color: DEFAULT_LIFE_BACKGROUND_COLOR,
        transparency_background: 1.0,
        fill_color: DEFAULT_LIFE_FILL_COLOR,
        transparency_fill: 1.0,
        text_color: DEFAULT_TEXT_COLOR,
        transparency_text: 1.0,
        border_color: DEFAULT_LIFE_BORDER_COLOR,
        border_weight: 1.4,
        round: 4.0,
        font_path: String::new(),
        font_name: String::new(),
        font_size: DEFAULT_BUTTON_FONT_SIZE,
        center_x: 0.0,
        center_y: 0.0,
        width: 0.36,
        height: 0.09,
        source_aspect: 4.0,
        z_index: 0,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

#[test]
fn life_bar_new_key_is_stable_life_unless_taken() {
    assert_eq!(life_bar_key_for_new(12, &[]), "life");
    let mut taken = life_bar(100.0, 100.0);
    taken.key = "life".to_string();
    assert_eq!(life_bar_key_for_new(12, &[taken]), "life_12");
    // Otra clave autogenerada no ocupa la canónica.
    let other = life_bar(100.0, 100.0);
    assert_eq!(life_bar_key_for_new(12, &[other]), "life");
}

#[test]
fn life_bar_migration_renames_only_autogenerated_key_once() {
    let mut bars = vec![life_bar(100.0, 100.0)];
    bars[0].id = 12;
    bars[0].key = "life_12".to_string();
    assert!(migrate_default_life_bar_key(&mut bars));
    assert_eq!(bars[0].key, "life");
    // Idempotente: la segunda pasada no encuentra autogenerada libre.
    assert!(!migrate_default_life_bar_key(&mut bars));
    assert_eq!(bars[0].key, "life");
}

#[test]
fn life_bar_migration_never_touches_user_keys_or_collides() {
    // Clave puesta por el usuario: intacta.
    let mut bars = vec![life_bar(100.0, 100.0)];
    bars[0].key = "salud".to_string();
    assert!(!migrate_default_life_bar_key(&mut bars));
    assert_eq!(bars[0].key, "salud");

    // Ya existe otra barra con "life": la autogenerada se queda.
    let mut canonical = life_bar(100.0, 100.0);
    canonical.id = 3;
    canonical.key = "life".to_string();
    let mut bars = vec![canonical, life_bar(100.0, 100.0)];
    bars[1].id = 12;
    bars[1].key = "life_12".to_string();
    assert!(!migrate_default_life_bar_key(&mut bars));
    assert_eq!(bars[1].key, "life_12");
}

#[test]
fn life_bar_active_resolution_none_marked_and_several() {
    // Ninguna marcada.
    let bars = vec![life_bar(100.0, 100.0), life_bar(100.0, 50.0)];
    assert!(resolved_active_life_bar(&bars).is_none());

    // Una marcada: es ella aunque haya otra con menor id sin marcar.
    let mut bars = vec![life_bar(100.0, 100.0), life_bar(100.0, 50.0)];
    bars[0].id = 1;
    bars[1].id = 2;
    bars[1].active = true;
    assert_eq!(resolved_active_life_bar(&bars).map(|b| b.id), Some(2));

    // Varias marcadas (save a mano): manda la de menor id.
    bars[0].active = true;
    assert_eq!(resolved_active_life_bar(&bars).map(|b| b.id), Some(1));
}

#[test]
fn life_bar_ensure_active_marks_canonical_or_lowest_id() {
    // Ninguna activa: marca la de clave "life" si existe.
    let mut bars = vec![life_bar(100.0, 100.0), life_bar(100.0, 100.0)];
    bars[0].id = 5;
    bars[1].id = 9;
    bars[1].key = "life".to_string();
    assert!(ensure_active_life_bar(&mut bars));
    assert_eq!(resolved_active_life_bar(&bars).map(|b| b.id), Some(9));
    // Idempotente.
    assert!(!ensure_active_life_bar(&mut bars));

    // Sin clave canónica: la de menor id.
    let mut bars = vec![life_bar(100.0, 100.0), life_bar(100.0, 100.0)];
    bars[0].id = 7;
    bars[1].id = 3;
    assert!(ensure_active_life_bar(&mut bars));
    assert_eq!(resolved_active_life_bar(&bars).map(|b| b.id), Some(3));

    // Varias marcadas: el ensure deja solo la de menor id.
    bars[0].active = true;
    bars[1].active = true;
    assert!(ensure_active_life_bar(&mut bars));
    assert_eq!(
        bars.iter()
            .filter(|b| b.active)
            .map(|b| b.id)
            .collect::<Vec<_>>(),
        vec![3]
    );

    assert!(!ensure_active_life_bar(&mut []));
}

#[test]
fn life_bar_set_active_is_atomic_radio() {
    let mut bars = vec![life_bar(100.0, 100.0), life_bar(100.0, 100.0)];
    bars[0].id = 1;
    bars[1].id = 2;
    bars[0].active = true;
    assert!(set_active_life_bar(&mut bars, 2));
    assert!(!bars[0].active && bars[1].active);
    assert!(!set_active_life_bar(&mut bars, 99));
    assert!(bars[1].active);
}

#[test]
fn life_bar_sanitize_fixes_non_positive_max_and_clamps_current() {
    let mut bar = life_bar(0.0, 50.0);
    bar.sanitize_health();
    assert_eq!(bar.max_health, DEFAULT_LIFE_MAX_HEALTH);
    assert_eq!(bar.current_health, 50.0);

    let mut bar = life_bar(-10.0, 999.0);
    bar.sanitize_health();
    assert_eq!(bar.max_health, 100.0);
    assert_eq!(bar.current_health, 100.0);

    let mut bar = life_bar(80.0, -5.0);
    bar.sanitize_health();
    assert_eq!(bar.current_health, 0.0);

    assert_eq!(sanitized_life_max_health(f32::NAN), 100.0);
    assert_eq!(clamped_life_current_health(150.0, 100.0), 100.0);
}

#[test]
fn life_bar_fraction_is_zero_half_and_full() {
    assert_eq!(life_bar(100.0, 0.0).fraction(), 0.0);
    assert_eq!(life_bar(100.0, 50.0).fraction(), 0.5);
    assert_eq!(life_bar(100.0, 100.0).fraction(), 1.0);
    // Fuera de rango clampea antes de fraccionar; máximo inválido no divide por cero.
    assert_eq!(life_bar(100.0, 250.0).fraction(), 1.0);
    assert_eq!(life_bar(0.0, 0.0).fraction(), 0.0);
}

#[test]
fn life_bar_damage_heal_and_set_clamp_to_range() {
    let mut bar = life_bar(100.0, 80.0);
    assert_eq!(bar.damage(30.0), 50.0);
    assert_eq!(bar.damage(999.0), 0.0);
    assert_eq!(bar.heal(25.0), 25.0);
    assert_eq!(bar.heal(999.0), 100.0);
    assert_eq!(bar.set_current_health(42.5), 42.5);
    assert_eq!(bar.set_current_health(-1.0), 0.0);
    // Montos inválidos/no positivos no tienen efecto.
    assert_eq!(bar.heal(-10.0), 0.0);
    assert_eq!(bar.damage(f32::NAN), 0.0);
}

#[test]
fn life_bar_display_text_drops_decimals_for_integers() {
    assert_eq!(life_bar(100.0, 75.0).display_text(), "75/100");
    assert_eq!(life_bar(100.0, 75.5).display_text(), "75.5/100");
    assert_eq!(life_bar(0.0, 0.0).display_text(), "0/100");
}

#[test]
fn state_colors_resolve_pressed_then_hover_then_none() {
    let button = button_with_states();
    // Sin estado: el render cae al color base (con su transparencia).
    assert_eq!(button.state_background_color(false, false), None);
    assert_eq!(button.state_text_color(false, false), None);
    // Hover: RGBA de estado tal cual (sin multiplicar por transparency_*).
    assert_eq!(
        button.state_background_color(true, false),
        Some([0.1, 0.2, 0.3, 0.4])
    );
    assert_eq!(
        button.state_text_color(true, false),
        Some([0.9, 0.8, 0.7, 0.6])
    );
    // Pressed gana al hover cuando está definido.
    assert_eq!(
        button.state_background_color(true, true),
        Some([0.5, 0.6, 0.7, 0.8])
    );
    // Pressed sin color propio cae en cascada al hover, no a la base.
    assert_eq!(
        button.state_text_color(true, true),
        Some([0.9, 0.8, 0.7, 0.6])
    );
    // Pressed sin foco (activación por teclado) sigue aplicando pressed.
    assert_eq!(
        button.state_background_color(false, true),
        Some([0.5, 0.6, 0.7, 0.8])
    );
}
