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
    ui.add_space(4.0);

    widgets::label_value(
        ui,
        crate::editor::i18n::tr(locale, "Texture detail distance"),
        &format!("{:.0} m", world.texture_detail_distance),
    );
    let mut distance = world.texture_detail_distance;
    if widgets::range_slider(
        ui,
        &mut distance,
        5.0,
        80.0,
        1.0,
        crate::editor::theme::CONTROL_BLUE,
    ) {
        actions.push(WorldAction::SetTextureDetailDistance(distance));
    }
    widgets::tiny(
        ui,
        crate::editor::i18n::tr(locale, "Longer distance = sharp textures further away."),
    );
}
