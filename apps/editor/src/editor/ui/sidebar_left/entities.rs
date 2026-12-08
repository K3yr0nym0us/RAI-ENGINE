use super::*;

/// Categoría de biblioteca que corresponde a cada acordeón de «Crear entidad».
/// Debe coincidir con `create_entity` (`mod.rs`) y con
/// `normalize_model_library_category` del motor.
fn category_for_entity_kind(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Character => "character",
        EntityKind::Environment => "environment",
        EntityKind::Object => "object",
        EntityKind::Weapon => "weapon",
        EntityKind::Projectile => "projectile",
        EntityKind::Animal => "animal",
        EntityKind::Creature => "creature",
    }
}

/// `true` si el modelo debe ofrecerse en el acordeón de `kind`.
/// Los modelos importados antes de la modal nativa (o con una categoría que el
/// motor no normaliza) se tratan como `object`, igual que hace el selector del
/// renderer (`CreateEntityFromModelModalBody`).
fn asset_matches_entity_kind(asset: &crate::editor::assets::AssetEntry, kind: EntityKind) -> bool {
    let expected = category_for_entity_kind(kind);
    match rai_engine_3d::ipc::normalize_model_library_category(asset.category.as_deref()) {
        Some(category) => category == expected,
        None => expected == "object",
    }
}

/// Estado de carga del recurso. El criterio de «elegible» es el del motor
/// (`AssetLists::model_is_selectable`): `baking_tiers` ya es usable y no muestra
/// spinner; solo `importing` y `failed` bloquean.
fn asset_load_state(asset: &crate::editor::assets::AssetEntry) -> widgets::ResourceState {
    if asset.is_selectable() {
        widgets::ResourceState::Ready
    } else if asset.state.as_deref() == Some("failed") {
        widgets::ResourceState::Failed
    } else {
        widgets::ResourceState::Loading
    }
}

/// Primera opción seleccionable; los recursos en carga o fallidos nunca se
/// preseleccionan (mismo criterio que la modal de reemplazo de modelo).
fn first_ready_path(list: &[&crate::editor::assets::AssetEntry]) -> Option<String> {
    list.iter()
        .find(|asset| asset_load_state(asset) == widgets::ResourceState::Ready)
        .map(|asset| asset.path.clone())
}

pub(super) fn entities_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    assets: &AssetLists,
    context: ProjectContext,
    locale: Locale,
    active_scene_id: u64,
    actions: &mut Vec<LeftAction>,
) {
    let mut kinds = vec![
        (
            EntityKind::Character,
            icons::USER,
            crate::editor::i18n::tr(locale, "Characters"),
            crate::editor::theme::SUCCESS,
        ),
        (
            EntityKind::Environment,
            icons::TREE,
            crate::editor::i18n::tr(locale, "Environment"),
            crate::editor::theme::INFO,
        ),
        (
            EntityKind::Object,
            icons::CUBE,
            crate::editor::i18n::tr(locale, "Objects"),
            crate::editor::theme::WARNING,
        ),
    ];
    if context.is_3d() {
        kinds.push((
            EntityKind::Weapon,
            icons::SHIELD,
            crate::editor::i18n::tr(locale, "Weapons"),
            crate::editor::theme::DANGER,
        ));
        kinds.push((
            EntityKind::Animal,
            icons::PAW_PRINT,
            crate::editor::i18n::tr(locale, "Animals"),
            crate::editor::theme::SUCCESS,
        ));
        kinds.push((
            EntityKind::Creature,
            icons::ALIEN,
            crate::editor::i18n::tr(locale, "Creatures"),
            crate::editor::theme::WARNING,
        ));
    }
    kinds.push((
        EntityKind::Projectile,
        icons::CIRCLE,
        crate::editor::i18n::tr(locale, "Projectiles"),
        crate::editor::theme::INFO,
    ));

    for (kind, icon, title, color) in kinds {
        entity_section(
            ui,
            state,
            kind,
            icon,
            title,
            color,
            assets,
            context,
            locale,
            active_scene_id,
            actions,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn entity_section(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    kind: EntityKind,
    icon: &str,
    title: &str,
    color: egui::Color32,
    assets: &AssetLists,
    context: ProjectContext,
    locale: Locale,
    active_scene_id: u64,
    actions: &mut Vec<LeftAction>,
) {
    let selected = if context.is_3d() {
        &mut state.selected_model
    } else {
        &mut state.selected_sprite
    };
    sub_at(ui, &mut state.open_sub, kind.id(), icon, title, |ui| {
        let asset_kind = if context.is_3d() {
            AssetKind::Model
        } else {
            AssetKind::Sprite
        };
        // Solo modelos globales o de la escena activa (los de otras escenas se
        // globalizan desde «Cargar desde otra escena»). En 3D, además, cada
        // acordeón ofrece únicamente los modelos de su categoría: la modal de
        // importación guarda la categoría en el recurso y el motor la reporta
        // en `models_list`. En 2D los sprites no tienen categoría y se listan
        // todos, como antes.
        let list: Vec<&crate::editor::assets::AssetEntry> = assets
            .assets(asset_kind)
            .iter()
            .filter(|asset| asset.is_visible_in_scene(active_scene_id))
            .filter(|asset| !context.is_3d() || asset_matches_entity_kind(asset, kind))
            .collect();
        if list.is_empty() {
            widgets::note(
                ui,
                crate::editor::i18n::tr(locale, "Load assets first in “Resources”."),
            );
            return;
        }

        // Los recursos aún en carga (o fallidos) no se pueden elegir ni
        // preseleccionar: el motor no puede instanciarlos todavía.
        let is_ready = |path: &str| {
            list.iter().any(|asset| {
                asset.path == path && asset_load_state(asset) == widgets::ResourceState::Ready
            })
        };
        if !selected.as_deref().is_some_and(is_ready) {
            *selected = first_ready_path(&list);
        }

        let options: Vec<(String, String, widgets::ResourceState)> = list
            .iter()
            .map(|asset| {
                (
                    asset.path.clone(),
                    asset.name.clone(),
                    asset_load_state(asset),
                )
            })
            .collect();
        let width = ui.available_width();
        widgets::combo_resource_string(ui, kind.id(), width, &options, selected);
        ui.add_space(2.0);

        let can_create = selected.as_deref().is_some_and(is_ready);
        ui.add_enabled_ui(can_create, |ui| {
            if widgets::wide_button_click_sized(
                ui,
                width,
                icons::PLUS,
                create_label(kind, context, locale),
                create_tooltip(kind, context, locale),
                color,
            ) && let Some(asset) = selected.clone()
            {
                actions.push(LeftAction::CreateEntity { kind, asset });
            }
        });
    });
}

pub(super) fn create_label(
    kind: EntityKind,
    context: ProjectContext,
    locale: Locale,
) -> &'static str {
    if context.is_3d() {
        match kind {
            EntityKind::Character => crate::editor::i18n::tr(locale, "Create character from model"),
            EntityKind::Environment => {
                crate::editor::i18n::tr(locale, "Create environment from model")
            }
            EntityKind::Object => crate::editor::i18n::tr(locale, "Create object from model"),
            EntityKind::Weapon => crate::editor::i18n::tr(locale, "Create weapon from model"),
            EntityKind::Projectile => {
                crate::editor::i18n::tr(locale, "Create projectile from model")
            }
            EntityKind::Animal => crate::editor::i18n::tr(locale, "Create animal from model"),
            EntityKind::Creature => crate::editor::i18n::tr(locale, "Create creature from model"),
        }
    } else {
        match kind {
            EntityKind::Character => crate::editor::i18n::tr(locale, "Create character"),
            EntityKind::Environment => crate::editor::i18n::tr(locale, "Add environment"),
            EntityKind::Object => crate::editor::i18n::tr(locale, "Add object"),
            EntityKind::Weapon => crate::editor::i18n::tr(locale, "Create weapon"),
            EntityKind::Projectile => crate::editor::i18n::tr(locale, "Add projectile"),
            EntityKind::Animal => crate::editor::i18n::tr(locale, "Create animal"),
            EntityKind::Creature => crate::editor::i18n::tr(locale, "Create creature"),
        }
    }
}

fn create_tooltip(kind: EntityKind, context: ProjectContext, locale: Locale) -> &'static str {
    if context.is_3d() {
        return crate::editor::i18n::tr(
            locale,
            "Spawn the entity in the scene using the selected model",
        );
    }
    match kind {
        EntityKind::Projectile => {
            crate::editor::i18n::tr(locale, "Create the projectile from the selected sprite")
        }
        _ => crate::editor::i18n::tr(locale, "Create the entity from the selected sprite"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(category: Option<&str>) -> crate::editor::assets::AssetEntry {
        crate::editor::assets::AssetEntry {
            name: "Modelo".into(),
            path: "model_test".into(),
            model_id: Some("model_test".into()),
            asset: None,
            category: category.map(str::to_string),
            state: Some("ready".into()),
            scene_id: None,
        }
    }

    const CATEGORIES: [EntityKind; 7] = [
        EntityKind::Character,
        EntityKind::Environment,
        EntityKind::Object,
        EntityKind::Weapon,
        EntityKind::Projectile,
        EntityKind::Animal,
        EntityKind::Creature,
    ];

    #[test]
    fn each_accordion_lists_only_its_own_category() {
        for kind in CATEGORIES {
            for other in CATEGORIES {
                let belongs = kind == other;
                assert_eq!(
                    asset_matches_entity_kind(&model(Some(category_for_entity_kind(other))), kind),
                    belongs,
                    "acordeón {:?} con modelo {:?}",
                    kind,
                    other
                );
            }
        }
    }

    #[test]
    fn uncategorized_or_invalid_models_are_objects_only() {
        for category in [None, Some("desconocida")] {
            assert!(asset_matches_entity_kind(
                &model(category),
                EntityKind::Object
            ));
            for kind in [
                EntityKind::Character,
                EntityKind::Environment,
                EntityKind::Weapon,
                EntityKind::Projectile,
                EntityKind::Animal,
                EntityKind::Creature,
            ] {
                assert!(!asset_matches_entity_kind(&model(category), kind));
            }
        }
    }

    #[test]
    fn base_player_model_is_only_offered_as_character() {
        // `bundled.rs` registra el jugador base con category = "character".
        let player = model(Some("character"));
        assert!(asset_matches_entity_kind(&player, EntityKind::Character));
        for kind in [
            EntityKind::Environment,
            EntityKind::Object,
            EntityKind::Weapon,
            EntityKind::Projectile,
            EntityKind::Animal,
            EntityKind::Creature,
        ] {
            assert!(!asset_matches_entity_kind(&player, kind));
        }
    }

    fn entry(path: &str, state: Option<&str>) -> crate::editor::assets::AssetEntry {
        crate::editor::assets::AssetEntry {
            name: path.to_string(),
            path: path.to_string(),
            model_id: Some(path.to_string()),
            asset: None,
            category: Some("character".to_string()),
            state: state.map(str::to_string),
            scene_id: None,
        }
    }

    #[test]
    fn loading_models_are_flagged_and_never_preselected() {
        let loading = entry("model_loading", Some("importing"));
        let failed = entry("model_failed", Some("failed"));
        let ready = entry("model_ready", Some("ready"));
        // Tiers superiores horneándose: el modelo ya se dibuja y se puede elegir.
        let baking = entry("model_baking", Some("baking_tiers"));
        let legacy = entry("sprite_legacy", None);

        assert_eq!(asset_load_state(&loading), widgets::ResourceState::Loading);
        assert_eq!(asset_load_state(&failed), widgets::ResourceState::Failed);
        assert_eq!(asset_load_state(&ready), widgets::ResourceState::Ready);
        assert_eq!(asset_load_state(&baking), widgets::ResourceState::Ready);
        // Recursos sin estado (sprites/antiguos) siguen siendo seleccionables.
        assert_eq!(asset_load_state(&legacy), widgets::ResourceState::Ready);

        let list = vec![&loading, &failed, &ready];
        assert_eq!(first_ready_path(&list).as_deref(), Some("model_ready"));

        let only_pending = vec![&loading, &failed];
        assert_eq!(first_ready_path(&only_pending), None);
    }
}
