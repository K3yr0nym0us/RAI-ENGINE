use super::*;

pub(super) fn msaa_body(
    ui: &mut egui::Ui,
    world: WorldSettings,
    locale: Locale,
    actions: &mut Vec<WorldAction>,
) {
    widgets::hint(
        ui,
        crate::editor::i18n::tr(
            locale,
            "More samples smooth edges at the cost of performance.",
        ),
    );
    widgets::caption(ui, crate::editor::i18n::tr(locale, "MSAA tier"));

    if let Some(index) = tier_choice(
        ui,
        locale,
        &MsaaTier::ALL,
        world.msaa_tier,
        MsaaTier::as_str,
        crate::editor::i18n::tr(locale, "MSAA tier"),
    ) {
        actions.push(WorldAction::SetMsaaTier(MsaaTier::ALL[index]));
    }

    let effective = if world.msaa_tier == MsaaTier::Low {
        crate::editor::i18n::tr(locale, "No MSAA (1×)").to_string()
    } else if world.msaa_sample_count < world.msaa_tier.desired_sample_count() {
        format!(
            "{}× {} ({} {})",
            world.msaa_sample_count,
            crate::editor::i18n::tr(locale, "effective"),
            crate::editor::i18n::tr(locale, "requested"),
            world.msaa_tier.desired_sample_count()
        )
    } else {
        format!(
            "{}× {}",
            world.msaa_sample_count,
            crate::editor::i18n::tr(locale, "effective")
        )
    };
    widgets::hint(ui, &effective);
}
