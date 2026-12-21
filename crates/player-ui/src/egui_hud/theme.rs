use std::sync::Arc;

use egui::{Color32, FontFamily, FontId, Stroke};

/// Tema visual y fuentes del HUD del juego.
///
/// Valores mínimos copiados de `crates/ui/src/theme.rs` (`apply` e
/// `install_fonts`, sin Phosphor: son iconos del editor, no del juego) para
/// que el binario standalone no arrastre el crate de UI del editor. Las
/// fuentes salen de `rai_engine_core::embedded_fonts` (infra compartida del
/// motor, ningún crate de editor). El panel es transparente: el HUD se
/// compone sobre la escena 3D, no sobre un fondo de ventana.
pub(super) fn apply_game_theme(ctx: &egui::Context) {
    install_game_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = Color32::from_rgb(0x09, 0x0b, 0x18);
        visuals.faint_bg_color = Color32::from_rgb(0x0f, 0x12, 0x25);
        visuals.extreme_bg_color = Color32::from_rgb(0x1f, 0x22, 0x37);
        visuals.override_text_color = Some(Color32::from_rgb(0xee, 0xf2, 0xff));
        visuals.selection.bg_fill = Color32::from_rgb(0x03, 0x55, 0xc4);
        visuals.hyperlink_color = Color32::from_rgb(0x4a, 0x90, 0xe8);
        let border = Stroke::new(1.0, Color32::from_rgb(0x2c, 0x31, 0x52));
        visuals.widgets.noninteractive.bg_stroke = border;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x12, 0x16, 0x2b);
        visuals.widgets.inactive.bg_stroke = border;
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.animation_time = 0.20;
        style.interaction.show_tooltips_only_when_still = false;
        style.interaction.tooltip_delay = 0.0;
        style.interaction.tooltip_grace_time = 0.0;
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(12.0));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
}

/// Fuentes del HUD del juego: Inter (Regular/Bold según peso) como
/// proporcional, con el fallback multilengüe empaquetado en core. Sin el
/// orden JP preferente del editor: la familia incluye ambas Noto y el
/// orden solo afecta a glifos solapados SC/JP.
fn install_game_fonts(ctx: &egui::Context) {
    use rai_engine_core::embedded_fonts as fonts_data;

    let mut fonts = egui::FontDefinitions::default();
    let insert = |fonts: &mut egui::FontDefinitions, name: &str, data: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(egui::FontData::from_static(data)));
    };
    insert(&mut fonts, "inter-regular", fonts_data::INTER_REGULAR);
    insert(&mut fonts, "inter-bold", fonts_data::INTER_BOLD);
    insert(&mut fonts, "Noto Sans SC", fonts_data::NOTO_SANS_SC_MEDIUM);
    insert(
        &mut fonts,
        "Noto Sans SC Bold",
        fonts_data::NOTO_SANS_SC_BOLD,
    );
    insert(&mut fonts, "Noto Sans JP", fonts_data::NOTO_SANS_JP_MEDIUM);
    insert(
        &mut fonts,
        "Noto Sans JP Bold",
        fonts_data::NOTO_SANS_JP_BOLD,
    );
    insert(&mut fonts, "Noto Sans Hebrew", fonts_data::NOTO_SANS_HEBREW);
    insert(&mut fonts, "Noto Sans Arabic", fonts_data::NOTO_SANS_ARABIC);
    insert(&mut fonts, "Fira Mono", fonts_data::FIRA_MONO);

    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.clear();
        family.push("inter-regular".to_owned());
        family.push("Noto Sans SC".to_owned());
        family.push("Noto Sans JP".to_owned());
        family.push("Noto Sans Hebrew".to_owned());
        family.push("Noto Sans Arabic".to_owned());
        family.push("NotoEmoji-Regular".to_owned());
        family.push("emoji-icon-font".to_owned());
    }
    fonts.families.insert(
        FontFamily::Name("rai-bold".into()),
        vec![
            "inter-bold".to_owned(),
            "inter-regular".to_owned(),
            "Noto Sans SC Bold".to_owned(),
            "Noto Sans JP Bold".to_owned(),
            "Noto Sans Hebrew".to_owned(),
            "Noto Sans Arabic".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.clear();
        family.push("Hack".to_owned());
        family.push("Fira Mono".to_owned());
        family.push("Noto Sans SC".to_owned());
        family.push("Noto Sans JP".to_owned());
        family.push("Noto Sans Hebrew".to_owned());
        family.push("Noto Sans Arabic".to_owned());
        family.push("inter-regular".to_owned());
        family.push("NotoEmoji-Regular".to_owned());
        family.push("emoji-icon-font".to_owned());
    }
    ctx.set_fonts(fonts);
}
