//! Paleta y estilo visual del editor.

use std::sync::Arc;

use egui::Color32;

pub const SIDEBAR_WIDTH: f32 = 268.0;
pub const TOP_BAR_HEIGHT: f32 = 46.0;
pub const MIN_WINDOW_WIDTH: f32 = 900.0;
pub const MIN_WINDOW_HEIGHT: f32 = 600.0;

pub const SIDEBAR_BG: Color32 = Color32::from_rgb(0x09, 0x0b, 0x18);
/// Separador oscuro entre las sidebars y el viewport del motor.
pub const SIDEBAR_DIVIDER: Color32 = Color32::from_rgb(0x0a, 0x0c, 0x16);
pub const PANEL_BG: Color32 = Color32::from_rgb(0x1f, 0x22, 0x37);
/// Fondo de los campos de texto: un paso más claro que `PANEL_BG` para que el
/// input no se camufle con el fondo de la modal (egui usa `PANEL_BG` por defecto).
pub const INPUT_BG: Color32 = Color32::from_rgb(0x2b, 0x30, 0x4f);
pub const LOG_BG: Color32 = Color32::from_rgb(0x03, 0x05, 0x0d);
pub const METRICS_BG: Color32 = Color32::from_rgb(0x05, 0x08, 0x17);
pub const METRICS_BORDER: Color32 = Color32::from_rgb(0x20, 0x25, 0x45);
// Colores del FPS en el panel de métricas (#4ade80 / #facc15 / #f87171).
pub const METRIC_FPS_GOOD: Color32 = Color32::from_rgb(0x4a, 0xde, 0x80);
pub const METRIC_FPS_WARN: Color32 = Color32::from_rgb(0xfa, 0xcc, 0x15);
pub const METRIC_FPS_BAD: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
pub const RANGE_TRACK: Color32 = Color32::from_rgb(0x49, 0x50, 0x57);
pub const SWITCH_OFF: Color32 = Color32::from_rgb(0x49, 0x50, 0x57);
/// Azul por defecto de los controles nativos (range/switch) en Bootstrap.
pub const CONTROL_BLUE: Color32 = Color32::from_rgb(0x0d, 0x6e, 0xfd);
#[allow(dead_code)] // La Fase 3/4 (acordeones) usa estos fondos.
pub const ACCORDION_BG: Color32 = Color32::from_rgb(0x0f, 0x12, 0x25);
pub const ACCORDION_HEADER_BG: Color32 = Color32::from_rgb(0x12, 0x16, 0x2b);
pub const ACCORDION_HEADER_HOVER: Color32 = Color32::from_rgb(0x1a, 0x1f, 0x3a);
pub const ACCORDION_OPEN_BG: Color32 = Color32::from_rgb(0x16, 0x1b, 0x34);
pub const BORDER: Color32 = Color32::from_rgb(0x2c, 0x31, 0x52);
/// Soft drop shadow behind floating cards (task toasts): translucent black.
pub const SHADOW: Color32 = Color32::from_rgba_unmultiplied_const(0, 0, 0, 110);
/// Neutral bars around the phone screen preview of the editor viewport.
/// Backing of text and controls laid over an image, legible on any texture.
pub const IMAGE_SCRIM: Color32 = Color32::from_rgba_unmultiplied_const(0, 0, 0, 175);
/// Veil over the image of something switched off.
pub const IMAGE_DIM: Color32 = Color32::from_rgba_unmultiplied_const(0, 0, 0, 150);
pub const PREVIEW_BARS: Color32 = Color32::from_rgb(0x16, 0x16, 0x18);
pub const ACCENT: Color32 = Color32::from_rgb(0x03, 0x55, 0xc4);
pub const TEXT: Color32 = Color32::from_rgb(0xee, 0xf2, 0xff);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0xc5, 0xc9, 0xe8);
/// Fondo del campo de texto bloqueado: mismo tono que `ACCORDION_HEADER_BG`,
/// un paso más oscuro que `PANEL_BG`, para que el rectángulo del campo se
/// distinga del panel sin parecer editable.
pub const INPUT_BG_DISABLED: Color32 = ACCORDION_HEADER_BG;
/// Texto del campo bloqueado: el gris atenuado del tema, legible sobre
/// `INPUT_BG_DISABLED` a opacidad plena.
pub const INPUT_TEXT_DISABLED: Color32 = TEXT_MUTED;
/// Dark text on the white assistant chat bubble (its light scope).
pub const TEXT_ON_WHITE: Color32 = Color32::from_rgb(0x17, 0x1b, 0x28);
/// Muted dark text on the white assistant chat bubble.
pub const TEXT_ON_WHITE_MUTED: Color32 = Color32::from_rgb(0x59, 0x61, 0x6f);
/// WARNING darkened enough to read on white (the bright amber does not).
pub const WARNING_ON_WHITE: Color32 = Color32::from_rgb(0x8a, 0x61, 0x08);
/// INFO darkened enough to read on white (the bright cyan does not).
pub const INFO_ON_WHITE: Color32 = Color32::from_rgb(0x0b, 0x6e, 0x8c);
/// User message card inside the white assistant bubble.
pub const BUBBLE_USER_BG: Color32 = Color32::from_rgb(0xdf, 0xe7, 0xf5);
/// Assistant message card inside the white assistant bubble.
pub const BUBBLE_ASSISTANT_BG: Color32 = Color32::from_rgb(0xec, 0xee, 0xf2);
/// SUCCESS darkened enough to read on white at small sizes.
pub const SUCCESS_ON_WHITE: Color32 = Color32::from_rgb(0x14, 0x6c, 0x43);
/// DANGER darkened enough to read on light bubble tints.
pub const DANGER_ON_WHITE: Color32 = Color32::from_rgb(0xb0, 0x2a, 0x37);
/// Light red fill of the assistant error banner (white bubble).
pub const BUBBLE_ERROR_BG: Color32 = Color32::from_rgb(0xfd, 0xe6, 0xe9);
/// Light amber fill of the assistant proposal card (white bubble).
pub const BUBBLE_WARNING_BG: Color32 = Color32::from_rgb(0xff, 0xf3, 0xd1);

// Bootstrap: success / info / danger / warning usados por los botones del sidebar.
#[allow(dead_code)] // La Fase 5 muestra avisos de normalización.
pub const WARNING: Color32 = Color32::from_rgb(0xff, 0xc1, 0x07);

// Bootstrap: success / info / danger / warning usados por los botones del sidebar.
pub const SUCCESS: Color32 = Color32::from_rgb(0x19, 0x87, 0x54);
/// Hover de los botones de acción verde (Bootstrap `.btn-success:hover`).
pub const SUCCESS_HOVER: Color32 = Color32::from_rgb(0x15, 0x73, 0x47);
pub const INFO: Color32 = Color32::from_rgb(0x0d, 0xca, 0xf0);
pub const DANGER: Color32 = Color32::from_rgb(0xdc, 0x35, 0x45);
/// Hover de los botones destructivos (Bootstrap `.btn-danger:hover`).
pub const DANGER_HOVER: Color32 = Color32::from_rgb(0xbb, 0x2d, 0x3b);
/// Verde apagado del botón Play de la barra superior.
pub const PLAY_BG: Color32 = Color32::from_rgb(0x2e, 0x6b, 0x4f);
/// Rojo apagado del botón Debug de la barra superior.
pub const DEBUG_BG: Color32 = Color32::from_rgb(0x8c, 0x3a, 0x44);
pub const WARNING_BADGE: Color32 = Color32::from_rgb(0xff, 0xc1, 0x07);
pub const WARNING_TEXT: Color32 = Color32::from_rgb(0x0d, 0x0d, 0x1a);
/// Gris de Bootstrap `.btn-secondary` (fondo de los botones Cancelar).
pub const OUTLINE_SECONDARY: Color32 = Color32::from_rgb(0x6c, 0x75, 0x7d);
/// Hover de `.btn-secondary` de Bootstrap.
pub const SECONDARY_HOVER: Color32 = Color32::from_rgb(0x5c, 0x63, 0x6a);
/// `.btn-outline-light` del CSS: texto blanco y borde `--app-primary-outline`.
pub const PRIMARY_OUTLINE: Color32 = Color32::from_rgb(0x3d, 0x6e, 0xb8);

// Fila activa de escenas (borde #38bdf8, fondo rgba(56,189,248,.08)).
pub const SCENE_ACTIVE_TEXT: Color32 = Color32::from_rgb(0x38, 0xbd, 0xf8);
pub const SCENE_ACTIVE_BG: Color32 = Color32::from_rgba_unmultiplied_const(56, 189, 248, 20);

// Badge de tipo de proyecto (verde del editor).
pub const BADGE_GREEN_TEXT: Color32 = Color32::from_rgb(0x34, 0xd3, 0x99);
pub const BADGE_GREEN_BG: Color32 = Color32::from_rgba_unmultiplied_const(0x34, 0xd3, 0x99, 0x18);
pub const BADGE_GREEN_BORDER: Color32 =
    Color32::from_rgba_unmultiplied_const(0x34, 0xd3, 0x99, 0x40);

/// Color de limpieza del swapchain en formato RGBA lineal.
///
/// Equivale a `#1f2237` (`PANEL_BG`) convertido a lineal para los swapchain sRGB
/// que prefiere el editor. Así el fondo general del editor y el de las ventanas
/// modales coinciden.
pub fn clear_color() -> [f32; 4] {
    [0.0137, 0.0160, 0.0382, 1.0]
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx, false);
    ctx.set_theme(egui::Theme::Dark);

    ctx.all_styles_mut(|style| {
        let mut visuals = egui::Visuals::dark();

        visuals.panel_fill = PANEL_BG;
        // `window_fill` se deja en el tono oscuro original: egui lo usa también
        // para los popups de los ComboBox, y no queremos teñir los dropdowns.
        visuals.window_fill = SIDEBAR_BG;
        visuals.faint_bg_color = ACCORDION_BG;
        visuals.extreme_bg_color = PANEL_BG;
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = ACCENT;
        visuals.hyperlink_color = Color32::from_rgb(0x4a, 0x90, 0xe8);
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
        visuals.widgets.inactive.bg_fill = ACCORDION_HEADER_BG;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDER);

        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        // Animación de despliegue de los acordeones (Bootstrap ~0.35 s; 0.20 s
        // se siente ágil sin ser instantánea).
        style.animation_time = 0.20;
        // Tooltips instantáneos: sin espera ni exigir que el ratón esté quieto.
        style.interaction.show_tooltips_only_when_still = false;
        style.interaction.tooltip_delay = 0.0;
        style.interaction.tooltip_grace_time = 0.0;

        // Tamaños base alineados con el CSS del renderer (html: 14 px).
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
    });
}

/// Reinstala las fuentes con el orden CJK del idioma activo.
pub fn set_font_language(ctx: &egui::Context, locale: crate::i18n::Locale) {
    install_fonts(ctx, locale.as_str() == "ja");
}

/// Instala las fuentes fijas del editor: Inter y el fallback multilengüe Noto.
///
/// No se consulta ninguna fuente del sistema operativo y no existe ajuste que
/// permita cambiarlas: los TTF se enlazan con `include_bytes!` (ver
/// `rai_engine_core::embedded_fonts`). Se conservan únicamente las fuentes que ya vienen
/// empaquetadas dentro de egui para los casos que Inter no cubre: Hack
/// (monoespaciada, la fuerza el editor de código) y las de emoji; Phosphor
/// aporta los iconos.
fn install_fonts(ctx: &egui::Context, prefer_japanese: bool) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "inter-regular".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::INTER_REGULAR,
        )),
    );
    fonts.font_data.insert(
        "inter-bold".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::INTER_BOLD,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans SC".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::NOTO_SANS_SC_MEDIUM,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans SC Bold".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::NOTO_SANS_SC_BOLD,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans JP".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::NOTO_SANS_JP_MEDIUM,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans JP Bold".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::NOTO_SANS_JP_BOLD,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans Hebrew".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::NOTO_SANS_HEBREW,
        )),
    );
    fonts.font_data.insert(
        "Noto Sans Arabic".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::NOTO_SANS_ARABIC,
        )),
    );
    fonts.font_data.insert(
        "Fira Mono".to_owned(),
        Arc::new(egui::FontData::from_static(
            rai_engine_core::embedded_fonts::FIRA_MONO,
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

    // Inter es la fuente de texto proporcional; Noto cubre los scripts del
    // preview multilengüe sin depender de fuentes instaladas en el sistema.
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.clear();
        family.push("inter-regular".to_owned());
        family.extend(cjk.iter().map(|name| (*name).to_owned()));
        family.push("Noto Sans Hebrew".to_owned());
        family.push("Noto Sans Arabic".to_owned());
        family.push("NotoEmoji-Regular".to_owned());
        family.push("emoji-icon-font".to_owned());
    }

    // Familia en negrita para `<strong>` y etiquetas de propiedades.
    fonts.families.insert(
        egui::FontFamily::Name("rai-bold".into()),
        vec![
            "inter-bold".to_owned(),
            "inter-regular".to_owned(),
            cjk_bold[0].to_owned(),
            cjk_bold[1].to_owned(),
            "Noto Sans Hebrew".to_owned(),
            "Noto Sans Arabic".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );

    // Monoespaciada: Hack (empaquetada en egui) para el editor de código; Fira
    // Mono y Noto quedan como respaldo de los glifos que Hack no contiene.
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        family.clear();
        family.push("Hack".to_owned());
        family.push("Fira Mono".to_owned());
        family.extend(cjk.iter().map(|name| (*name).to_owned()));
        family.push("Noto Sans Hebrew".to_owned());
        family.push("Noto Sans Arabic".to_owned());
        family.push("inter-regular".to_owned());
        family.push("NotoEmoji-Regular".to_owned());
        family.push("emoji-icon-font".to_owned());
    }

    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    // Los glifos de Phosphor (área de uso privado) deben resolverse también en
    // la familia bold y en la monoespaciada, o salen como cuadrado.
    if let Some(family) = fonts
        .families
        .get_mut(&egui::FontFamily::Name("rai-bold".into()))
        && !family.iter().any(|name| name == "phosphor")
    {
        // Antes de las fuentes de emoji: `emoji-icon-font` también usa el área
        // privada y podría capturar algún código de Phosphor.
        family.insert(1, "phosphor".to_owned());
    }
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace)
        && !family.iter().any(|name| name == "phosphor")
    {
        family.insert(1, "phosphor".to_owned());
    }

    ctx.set_fonts(fonts);

    log::info!(
        "[editor] fuentes Inter + fallback Noto/Fira empaquetadas instaladas (sin fuentes del SO)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let linear = |channel: u8| {
            let v = f32::from(channel) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (lighter, darker) = (luminance(a), luminance(b));
        let (lighter, darker) = if lighter >= darker {
            (lighter, darker)
        } else {
            (darker, lighter)
        };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn disabled_input_text_is_legible_on_its_background() {
        // El valor bloqueado se lee sin esfuerzo sobre el fondo del campo…
        assert!(contrast(INPUT_TEXT_DISABLED, INPUT_BG_DISABLED) >= 4.5);
        assert!(contrast(INPUT_TEXT_DISABLED, PANEL_BG) >= 4.5);
        // …y el fondo del campo se distingue del panel (más oscuro) y del
        // fondo editable (`INPUT_BG`, más claro).
        assert!(luminance(INPUT_BG_DISABLED) < luminance(PANEL_BG));
        assert!(luminance(INPUT_BG_DISABLED) < luminance(INPUT_BG));
    }
}
