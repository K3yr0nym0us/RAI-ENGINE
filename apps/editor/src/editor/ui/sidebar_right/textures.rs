use super::*;

pub(super) fn textures_body(
    ui: &mut egui::Ui,
    world: WorldSettings,
    locale: Locale,
    importing: bool,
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

    // Mientras el motor re-sube texturas o importa un modelo, el selector queda
    // bloqueado: el bake de un import se orienta al tier activo y no debe
    // cambiar a mitad.
    let applying = world.texture_tier_apply;
    let blocked = applying.is_some() || importing;
    let hint = if importing {
        crate::editor::i18n::tr(locale, "Importing model...")
    } else {
        crate::editor::i18n::tr(locale, "Texture quality tier")
    };
    ui.add_enabled_ui(!blocked, |ui| {
        if let Some(index) = tier_choice(
            ui,
            locale,
            &TextureTier::ALL,
            world.graphics_texture_tier,
            TextureTier::as_str,
            hint,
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
    } else if importing {
        widgets::inline_loader(ui, crate::editor::i18n::tr(locale, "Importing model..."));
    }
    // El LOD de malla completa el mismo sistema de calidad visual del mundo.
    ui.add_space(6.0);
    super::lod::lod_body(ui, world, locale, actions);
}
