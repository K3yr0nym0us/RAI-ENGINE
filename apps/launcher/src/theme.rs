//! Launcher palette and metrics.

use std::sync::Arc;

use egui::Color32;

// Window: 1280x800, minimum 900x600, root background #050508.
pub const WINDOW_WIDTH: f64 = 1280.0;
pub const WINDOW_HEIGHT: f64 = 800.0;
pub const MIN_WINDOW_WIDTH: f64 = 900.0;
pub const MIN_WINDOW_HEIGHT: f64 = 600.0;

pub const BACKGROUND: Color32 = Color32::from_rgb(0x05, 0x05, 0x08);
pub const CARD_BG: Color32 = Color32::from_rgba_premultiplied(13, 15, 28, 255);
pub const BORDER: Color32 = Color32::from_rgb(0x2c, 0x31, 0x52);
pub const ACCENT: Color32 = Color32::from_rgb(0x03, 0x55, 0xc4);
/// Open-save card: warm folder yellow.
pub const ACCENT_OPEN: Color32 = Color32::from_rgb(0xf5, 0xc5, 0x42);
pub const ACCENT_2D: Color32 = Color32::from_rgb(0x38, 0xbd, 0xf8);
pub const ACCENT_3D: Color32 = Color32::from_rgb(0x34, 0xd3, 0x99);
pub const TITLE: Color32 = Color32::from_rgb(0xe2, 0xe8, 0xf0);
pub const MUTED: Color32 = Color32::from_rgb(0x6b, 0x72, 0x80);
pub const FOOTER: Color32 = Color32::from_rgb(0x37, 0x41, 0x51);
pub const TOGGLE_BG: Color32 = Color32::from_rgb(0x0f, 0x11, 0x20);
pub const TOGGLE_TEXT: Color32 = Color32::from_rgb(0x94, 0xa3, 0xb8);
pub const TOGGLE_TEXT_HOVER: Color32 = Color32::from_rgb(0xcb, 0xd5, 0xe1);
pub const ERROR: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);

// Layout: selector cards and spacing.
pub const LOGO_SIZE: f32 = 200.0;
pub const LOGO_MARGIN_BOTTOM: f32 = 16.0;
pub const SUBTITLE_FONT_SIZE: f32 = 24.24;
pub const SUBTITLE_LETTER_SPACING: f32 = 0.05 * SUBTITLE_FONT_SIZE;
pub const SUBTITLE_MARGIN_TOP: f32 = 8.0;
pub const SUBTITLE_MARGIN_BOTTOM: f32 = 24.0;
pub const CARD_WIDTH: f32 = 220.0;
pub const CARD_HEIGHT: f32 = 223.0;
pub const CARD_PADDING_X: f32 = 20.0;
pub const CARD_PADDING_TOP: f32 = 28.0;
pub const CARD_RADIUS: u8 = 12;
pub const CARD_GAP: f32 = 24.0;
pub const SEPARATOR_WIDTH: f32 = 1.0;
pub const SEPARATOR_MARGIN: f32 = 4.0;
pub const CARD_ICON_SIZE: f32 = 42.0;
pub const CARD_ICON_MARGIN_BOTTOM: f32 = 10.0;
pub const CARD_BADGE_HEIGHT: f32 = 24.0;
pub const CARD_BADGE_MARGIN_BOTTOM: f32 = 10.0;
pub const CARD_TITLE_FONT_SIZE: f32 = 15.0;
pub const CARD_TITLE_LINE_HEIGHT: f32 = 22.5;
pub const CARD_TITLE_MARGIN_BOTTOM: f32 = 8.0;
pub const CARD_DESC_FONT_SIZE: f32 = 12.0;
pub const CARD_DESC_LINE_HEIGHT: f32 = 18.0;
pub const FOOTER_FONT_SIZE: f32 = 12.0;
pub const FOOTER_LETTER_SPACING: f32 = 0.04 * FOOTER_FONT_SIZE;
pub const FOOTER_MARGIN_TOP: f32 = 48.0;
pub const UPDATE_FONT_SIZE: f32 = 11.0;
pub const UPDATE_MARGIN_TOP: f32 = 8.0;
pub const TOGGLE_TOP: f32 = 16.0;
pub const TOGGLE_RIGHT: f32 = 16.0;
pub const TOGGLE_HEIGHT: f32 = 30.0;

pub const BOLD_FAMILY: &str = "rer-bold";

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter_18pt-Regular.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter_18pt-Bold.ttf");

/// Reinstalls fonts with the CJK order of the active language.
pub fn set_font_language(ctx: &egui::Context, locale: crate::i18n::Locale) {
    install_fonts(ctx, locale.as_str() == "ja");
}

/// Installs the launcher fonts and dark style.
pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx, false);
    ctx.set_theme(egui::Theme::Dark);

    ctx.all_styles_mut(|style| {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = TOGGLE_BG;
        visuals.override_text_color = Some(TITLE);
        visuals.selection.bg_fill = ACCENT;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDER);
        style.visuals = visuals;

        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.animation_time = 0.18;
        style.interaction.show_tooltips_only_when_still = false;
        style.interaction.tooltip_delay = 0.0;
        style.interaction.tooltip_grace_time = 0.0;

        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
    });
}

fn install_fonts(ctx: &egui::Context, prefer_japanese: bool) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "inter-regular".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_REGULAR)),
    );
    fonts.font_data.insert(
        "inter-bold".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_BOLD)),
    );
    fonts.font_data.insert(
        "Noto Sans SC".to_owned(),
        Arc::new(egui::FontData::from_static(
            rer_engine_core::embedded_fonts::NOTO_SANS_SC_MEDIUM,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans SC Bold".to_owned(),
        Arc::new(egui::FontData::from_static(
            rer_engine_core::embedded_fonts::NOTO_SANS_SC_BOLD,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans JP".to_owned(),
        Arc::new(egui::FontData::from_static(
            rer_engine_core::embedded_fonts::NOTO_SANS_JP_MEDIUM,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans JP Bold".to_owned(),
        Arc::new(egui::FontData::from_static(
            rer_engine_core::embedded_fonts::NOTO_SANS_JP_BOLD,
        )),
    );

    let cjk = if prefer_japanese {
        ["Noto Sans JP", "Noto Sans SC"]
    } else {
        ["Noto Sans SC", "Noto Sans JP"]
    };
    let cjk_bold = if prefer_japanese {
        ["Noto Sans JP Bold", "Noto Sans SC Bold"]
    } else {
        ["Noto Sans SC Bold", "Noto Sans JP Bold"]
    };

    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.clear();
        family.push("inter-regular".to_owned());
        family.extend(cjk.iter().map(|name| (*name).to_owned()));
        family.push("NotoEmoji-Regular".to_owned());
        family.push("emoji-icon-font".to_owned());
    }

    fonts.families.insert(
        egui::FontFamily::Name(BOLD_FAMILY.into()),
        vec![
            "inter-bold".to_owned(),
            "inter-regular".to_owned(),
            cjk_bold[0].to_owned(),
            cjk_bold[1].to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );

    ctx.set_fonts(fonts);
}

/// Swapchain clear color for `#050508`, converted to linear (sRGB swapchains).
pub fn clear_color() -> [f32; 4] {
    [
        srgb_to_linear(0x05),
        srgb_to_linear(0x05),
        srgb_to_linear(0x08),
        1.0,
    ]
}

fn srgb_to_linear(channel: u8) -> f32 {
    let value = f32::from(channel) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}
