use super::*;

pub(super) fn textures_body(
    ui: &mut egui::Ui,
    world: WorldSettings,
    locale: Locale,
    actions: &mut Vec<WorldAction>,
) {
    widgets::hint(
        ui,
        crate::editor::i18n::tr(
            locale,
            "Applies to all engine textures: models, assets and generated worlds.",
        ),
    );
    widgets::caption(ui, crate::editor::i18n::tr(locale, "Resolution tier"));

    // Mientras el motor re-sube texturas, el selector queda bloqueado.
    let applying = world.texture_tier_apply;
    ui.add_enabled_ui(applying.is_none(), |ui| {
        if let Some(index) = tier_choice(
            ui,
            locale,
            &TextureTier::ALL,
            world.graphics_texture_tier,
            TextureTier::as_str,
            crate::editor::i18n::tr(locale, "Texture quality tier"),
        ) {
            actions.push(WorldAction::SetTextureTier(TextureTier::ALL[index]));
        }
    });
    if let Some((done, total)) = applying {
        let base = crate::editor::i18n::tr(locale, "Applying texture quality...");
        let text = if total > 0 {
            format!("{base} ({done}/{total})")
        } else {
            base.to_string()
        };
        widgets::inline_loader(ui, &text);
    }
    // El LOD de malla completa el mismo sistema de calidad visual del mundo.
    ui.add_space(6.0);
    super::lod::lod_body(ui, world, locale, actions);
}
