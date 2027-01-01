//! Catálogo de «Crear entidad»: categorías y recursos ofrecidos por la
//! ventana nativa de creación (`ui::create_entity_modal`).
//!
//! La rejilla de tarjetas de la modal consume este catálogo: categorías,
//! filtrado por escena/categoría y acción de creación al elegir un recurso.

use super::*;

/// Categoría de biblioteca que corresponde a cada categoría de «Crear entidad».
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

/// `true` si el modelo debe ofrecerse en la categoría de `kind`.
/// Los modelos sin categoría (o con una que el motor no normaliza) se
/// tratan como `object`.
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

/// Una pestaña de la ventana «Crear entidad»: tipo de entidad, su icono y el
/// color de acento que usaba el botón de creación del acordeón.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EntityKindEntry {
    pub kind: EntityKind,
    pub icon: &'static str,
    /// English source text for `tr`, as in `ModelCategory::title`.
    pub title_source: &'static str,
    pub color: egui::Color32,
}

/// Categorías creables del proyecto: personaje/entorno/objeto siempre,
/// armas/animales/criaturas solo en 3D y proyectiles al final en ambos modos.
pub(crate) fn entity_kind_catalog(context: ProjectContext) -> Vec<EntityKindEntry> {
    let mut kinds = vec![
        EntityKindEntry {
            kind: EntityKind::Character,
            icon: icons::USER,
            title_source: "Characters",
            color: crate::editor::theme::SUCCESS,
        },
        EntityKindEntry {
            kind: EntityKind::Environment,
            icon: icons::TREE,
            title_source: "Environment",
            color: crate::editor::theme::INFO,
        },
        EntityKindEntry {
            kind: EntityKind::Object,
            icon: icons::CUBE,
            title_source: "Objects",
            color: crate::editor::theme::WARNING,
        },
    ];
    if context.is_3d() {
        kinds.push(EntityKindEntry {
            kind: EntityKind::Weapon,
            icon: icons::SHIELD,
            title_source: "Weapons",
            color: crate::editor::theme::DANGER,
        });
        kinds.push(EntityKindEntry {
            kind: EntityKind::Animal,
            icon: icons::PAW_PRINT,
            title_source: "Animals",
            color: crate::editor::theme::SUCCESS,
        });
        kinds.push(EntityKindEntry {
            kind: EntityKind::Creature,
            icon: icons::ALIEN,
            title_source: "Creatures",
            color: crate::editor::theme::WARNING,
        });
    }
    kinds.push(EntityKindEntry {
        kind: EntityKind::Projectile,
        icon: icons::CIRCLE,
        title_source: "Projectiles",
        color: crate::editor::theme::INFO,
    });
    kinds
}

/// Recursos ofrecidos para crear entidades de `kind`.
///
/// Solo modelos globales o de la escena activa (los de otras escenas se
/// globalizan desde «Cargar desde otra escena»). En 3D, además, cada
/// categoría ofrece únicamente los modelos de su categoría: la modal de
/// importación guarda la categoría en el recurso y el motor la reporta en
/// `models_list`. En 2D los sprites no tienen categoría y se listan todos.
pub(crate) fn assets_for_kind(
    assets: &AssetLists,
    context: ProjectContext,
    kind: EntityKind,
    active_scene_id: u64,
) -> Vec<&crate::editor::assets::AssetEntry> {
    let asset_kind = if context.is_3d() {
        AssetKind::Model
    } else {
        AssetKind::Sprite
    };
    assets
        .assets(asset_kind)
        .iter()
        .filter(|asset| asset.is_visible_in_scene(active_scene_id))
        .filter(|asset| !context.is_3d() || asset_matches_entity_kind(asset, kind))
        // Las variantes de un pack se eligen dentro de la vista del pack, no
        // como tarjetas sueltas en la categoría.
        .filter(|asset| {
            !context.is_3d()
                || !asset
                    .model_id
                    .as_deref()
                    .is_some_and(|id| assets.is_pack_part(id))
        })
        .collect()
}

/// De dónde sale la miniatura de una tarjeta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ThumbnailSource {
    /// Preview renderizada del modelo (caché `model_thumbnails`, cargada en el
    /// contexto egui de la propia modal).
    Model(String),
    /// Glifo de la categoría para sprites 2D y modelos sin `model_id` o aún
    /// sin preview.
    Icon(&'static str),
}

/// Miniatura de la tarjeta de `asset` en la categoría `kind_icon`.
pub(crate) fn thumbnail_source(
    context: ProjectContext,
    kind_icon: &'static str,
    asset: &crate::editor::assets::AssetEntry,
) -> ThumbnailSource {
    if context.is_3d()
        && let Some(model_id) = asset.model_id.as_deref().filter(|id| !id.is_empty())
    {
        return ThumbnailSource::Model(model_id.to_string());
    }
    ThumbnailSource::Icon(kind_icon)
}

/// Una tarjeta de la rejilla: un recurso elegible (o aún no) para crear una
/// entidad de `kind`. Al hacer clic se ejecuta la misma acción que el botón
/// del acordeón (`create_entity(app, kind, asset)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreateEntityCard {
    pub kind: EntityKind,
    /// `model_id` in 3D, image path in 2D: what `create_entity` takes.
    pub asset: String,
    pub asset_name: String,
    pub load_state: widgets::ResourceState,
    /// Importando u horneando tiers: la tarjeta muestra su loader.
    pub is_loading: bool,
    /// Solo los recursos listos pueden crear la entidad; en carga o fallidos
    /// la tarjeta no responde, como el botón deshabilitado del acordeón.
    pub can_create: bool,
    pub thumbnail: ThumbnailSource,
    /// Pack 3D: la tarjeta abre la vista interna del pack en vez de crear.
    pub is_pack: bool,
}

/// Tarjetas de la categoría `entry`: un recurso por tarjeta, en el orden de
/// la lista de recursos.
pub(crate) fn create_entity_cards(
    assets: &AssetLists,
    context: ProjectContext,
    entry: &EntityKindEntry,
    active_scene_id: u64,
) -> Vec<CreateEntityCard> {
    assets_for_kind(assets, context, entry.kind, active_scene_id)
        .into_iter()
        .map(|asset| {
            let load_state = asset_load_state(asset);
            let is_pack = context.is_3d()
                && asset.model_id.as_deref().is_some_and(|model_id| {
                    assets.is_model_pack(model_id)
                        || rai_engine_3d::assets::bundled_environment_models::is_model_pack_id(
                            model_id,
                        )
                });
            CreateEntityCard {
                kind: entry.kind,
                asset: if context.is_3d() {
                    asset.resource_id().to_string()
                } else {
                    asset.path.clone()
                },
                asset_name: asset.name.clone(),
                load_state,
                is_loading: matches!(asset.state.as_deref(), Some("importing" | "baking_tiers")),
                can_create: load_state == widgets::ResourceState::Ready,
                thumbnail: thumbnail_source(context, entry.icon, asset),
                is_pack,
            }
        })
        .collect()
}

pub(crate) fn create_label(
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

pub(crate) fn create_tooltip(
    kind: EntityKind,
    context: ProjectContext,
    locale: Locale,
) -> &'static str {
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
    use crate::editor::context::ProjectType;

    fn context_2d() -> ProjectContext {
        ProjectContext::new(ProjectType::TwoD, None)
    }

    fn context_3d() -> ProjectContext {
        ProjectContext::new(ProjectType::ThreeD, None)
    }

    fn model(category: Option<&str>) -> crate::editor::assets::AssetEntry {
        crate::editor::assets::AssetEntry {
            id: None,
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
    fn each_category_lists_only_its_own_category() {
        for kind in CATEGORIES {
            for other in CATEGORIES {
                let belongs = kind == other;
                assert_eq!(
                    asset_matches_entity_kind(&model(Some(category_for_entity_kind(other))), kind),
                    belongs,
                    "categoría {:?} con modelo {:?}",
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

    fn entry(
        path: &str,
        state: Option<&str>,
        category: Option<&str>,
        scene_id: Option<u32>,
    ) -> crate::editor::assets::AssetEntry {
        crate::editor::assets::AssetEntry {
            id: None,
            name: path.to_string(),
            path: path.to_string(),
            model_id: Some(path.to_string()),
            asset: None,
            category: category.map(str::to_string),
            state: state.map(str::to_string),
            scene_id,
        }
    }

    #[test]
    fn loading_models_are_flagged_and_never_creatable() {
        let loading = entry("model_loading", Some("importing"), Some("character"), None);
        let failed = entry("model_failed", Some("failed"), Some("character"), None);
        let ready = entry("model_ready", Some("ready"), Some("character"), None);
        // Tiers superiores horneándose: el modelo ya se dibuja y se puede usar.
        let baking = entry(
            "model_baking",
            Some("baking_tiers"),
            Some("character"),
            None,
        );
        let legacy = entry("sprite_legacy", None, Some("character"), None);

        assert_eq!(asset_load_state(&loading), widgets::ResourceState::Loading);
        assert_eq!(asset_load_state(&failed), widgets::ResourceState::Failed);
        assert_eq!(asset_load_state(&ready), widgets::ResourceState::Ready);
        assert_eq!(asset_load_state(&baking), widgets::ResourceState::Ready);
        // Recursos sin estado (p. ej. sprites) siguen siendo usables.
        assert_eq!(asset_load_state(&legacy), widgets::ResourceState::Ready);

        let assets = AssetLists {
            models: vec![loading, failed, ready, baking],
            ..Default::default()
        };
        let catalog = entity_kind_catalog(context_3d());
        let character = catalog
            .iter()
            .find(|entry| entry.kind == EntityKind::Character)
            .expect("categoría personaje");
        let cards = create_entity_cards(&assets, context_3d(), character, 1);

        let by_path: std::collections::HashMap<&str, &CreateEntityCard> = cards
            .iter()
            .map(|card| (card.asset.as_str(), card))
            .collect();
        assert!(!by_path["model_loading"].can_create);
        assert!(!by_path["model_failed"].can_create);
        assert!(by_path["model_ready"].can_create);
        assert!(by_path["model_baking"].can_create);
        // En carga/horneado la tarjeta muestra su loader; el resto, no.
        assert!(by_path["model_loading"].is_loading);
        assert!(by_path["model_baking"].is_loading);
        assert!(!by_path["model_ready"].is_loading);
        assert!(!by_path["model_failed"].is_loading);
    }

    #[test]
    fn catalog_keeps_the_accordion_categories_and_order() {
        let two_d: Vec<EntityKind> = entity_kind_catalog(context_2d())
            .iter()
            .map(|entry| entry.kind)
            .collect();
        assert_eq!(
            two_d,
            [
                EntityKind::Character,
                EntityKind::Environment,
                EntityKind::Object,
                EntityKind::Projectile,
            ]
        );

        let three_d: Vec<EntityKind> = entity_kind_catalog(context_3d())
            .iter()
            .map(|entry| entry.kind)
            .collect();
        assert_eq!(
            three_d,
            [
                EntityKind::Character,
                EntityKind::Environment,
                EntityKind::Object,
                EntityKind::Weapon,
                EntityKind::Animal,
                EntityKind::Creature,
                EntityKind::Projectile,
            ]
        );

        // Cada categoría conserva su icono del acordeón, sin repetir.
        let mut icons: Vec<&str> = entity_kind_catalog(context_3d())
            .iter()
            .map(|entry| entry.icon)
            .collect();
        icons.sort_unstable();
        icons.dedup();
        assert_eq!(icons.len(), 7);
    }

    #[test]
    fn cards_filter_by_kind_category_and_active_scene_in_3d() {
        let assets = AssetLists {
            models: vec![
                entry("hero", Some("ready"), Some("character"), None),
                entry("npc", Some("ready"), Some("character"), Some(1)),
                entry("other_scene", Some("ready"), Some("character"), Some(2)),
                entry("tree", Some("ready"), Some("environment"), Some(1)),
            ],
            ..Default::default()
        };
        let catalog = entity_kind_catalog(context_3d());
        let entry_for = |kind: EntityKind| {
            catalog
                .iter()
                .find(|entry| entry.kind == kind)
                .expect("categoría del catálogo")
        };

        let characters =
            create_entity_cards(&assets, context_3d(), entry_for(EntityKind::Character), 1);
        let names: Vec<&str> = characters.iter().map(|card| card.asset.as_str()).collect();
        assert_eq!(names, ["hero", "npc"]);

        let environment =
            create_entity_cards(&assets, context_3d(), entry_for(EntityKind::Environment), 1);
        assert_eq!(environment.len(), 1);
        assert_eq!(environment[0].asset, "tree");
        assert_eq!(environment[0].kind, EntityKind::Environment);
    }

    #[test]
    fn cards_in_2d_list_every_sprite_for_every_kind() {
        // Sin categorías en 2D: el mismo sprite sirve para cualquier entidad.
        let assets = AssetLists {
            sprites: vec![
                entry("hero_sprite", None, None, None),
                entry("tree_sprite", None, None, Some(1)),
                entry("other_scene", None, None, Some(2)),
            ],
            ..Default::default()
        };
        for entry in entity_kind_catalog(context_2d()) {
            let cards = create_entity_cards(&assets, context_2d(), &entry, 1);
            assert_eq!(cards.len(), 2, "categoría {:?}", entry.kind);
            assert!(cards.iter().all(|card| card.can_create));
            assert!(cards.iter().all(|card| card.kind == entry.kind));
        }
    }

    #[test]
    fn pack_card_stays_top_level_and_its_parts_are_offered_inside_the_pack() {
        let mut pack = entry("pack_test", Some("ready"), Some("environment"), None);
        pack.name = "Trees Pack".into();
        let part = entry("model_part_a", Some("ready"), Some("environment"), None);
        let mut assets = AssetLists {
            models: vec![pack, part],
            ..Default::default()
        };
        assets.model_packs.insert(
            "pack_test".to_string(),
            vec![crate::editor::assets::PackPartEntry {
                name: "Trunk A".into(),
                model_id: "model_part_a".into(),
                category: Some("environment".into()),
            }],
        );
        assets
            .model_pack_parts
            .insert("model_part_a".into(), "pack_test".into());
        let catalog = entity_kind_catalog(context_3d());
        let environment = catalog
            .iter()
            .find(|entry| entry.kind == EntityKind::Environment)
            .expect("categoría entorno");
        let cards = create_entity_cards(&assets, context_3d(), environment, 1);
        assert_eq!(cards.len(), 1);
        assert!(cards[0].is_pack);
        assert_eq!(cards[0].asset, "pack_test");
        assert_eq!(assets.pack_parts(&cards[0].asset).len(), 1);
    }

    #[test]
    fn thumbnail_source_is_model_in_3d_and_kind_icon_otherwise() {
        let mut with_id = entry("hero", Some("ready"), Some("character"), None);
        assert_eq!(
            thumbnail_source(context_3d(), icons::USER, &with_id),
            ThumbnailSource::Model("hero".to_string())
        );

        with_id.model_id = None;
        assert_eq!(
            thumbnail_source(context_3d(), icons::USER, &with_id),
            ThumbnailSource::Icon(icons::USER)
        );

        // En 2D no hay previews de modelo: la tarjeta usa el glifo de la
        // categoría aunque el sprite traiga un id.
        let sprite = entry("hero_sprite", None, None, None);
        assert_eq!(
            thumbnail_source(context_2d(), icons::USER, &sprite),
            ThumbnailSource::Icon(icons::USER)
        );
    }
}
