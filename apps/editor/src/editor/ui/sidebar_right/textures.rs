use super::*;

use crate::editor::assets::TierSelectorLock;

/// Texto del loader para cada motivo de bloqueo del selector.
fn lock_message(locale: Locale, lock: TierSelectorLock) -> &'static str {
    match lock {
        TierSelectorLock::Importing => crate::editor::i18n::tr(locale, "Importing model..."),
        TierSelectorLock::BakingTiers => crate::editor::i18n::tr(locale, "Baking texture tiers..."),
        TierSelectorLock::ApplyingTier => {
            crate::editor::i18n::tr(locale, "Applying texture quality...")
        }
    }
}

pub(super) fn textures_body(
    ui: &mut egui::Ui,
    world: WorldSettings,
    locale: Locale,
    lock: Option<TierSelectorLock>,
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

    // Bloqueado mientras el motor tenga trabajo de texturas (import, bake,
    // repack o tier encolado) o mientras se aplica un cambio de tier. La
    // pastilla siempre muestra el último tier confirmado.
    let blocked = lock.is_some();
    let hint = lock.map_or_else(
        || crate::editor::i18n::tr(locale, "Texture quality tier"),
        |lock| lock_message(locale, lock),
    );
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
    if let Some(pending) = world.texture_tier_pending {
        let text = format!(
            "{}: {}",
            crate::editor::i18n::tr(locale, "Pending tier change"),
            tier_label(locale, pending.as_str())
        );
        widgets::hint(ui, &text);
    }
    if let Some(lock) = lock {
        if lock == TierSelectorLock::ApplyingTier {
            if let Some((done, total)) = world.texture_tier_apply {
                let base = lock_message(locale, lock);
                let text = if total > 0 {
                    format!("{base} ({done}/{total})")
                } else {
                    base.to_string()
                };
                widgets::inline_loader(ui, &text);
            } else {
                widgets::inline_loader(ui, lock_message(locale, lock));
            }
        } else {
            widgets::inline_loader(ui, lock_message(locale, lock));
        }
    }
    // El LOD de malla completa el mismo sistema de calidad visual del mundo.
    ui.add_space(6.0);
    super::lod::lod_body(ui, world, locale, actions);
}
