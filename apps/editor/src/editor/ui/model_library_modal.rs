//! Ventana nativa de la biblioteca de modelos.
//!
//! Sustituye a los sub-acordeones de Recursos → Modelos: el sidebar deja un
//! único botón y aquí viven las pestañas por categoría, la rejilla de modelos
//! importados y la importación en la categoría activa. La importación reutiliza
//! el mismo pipeline que el resto del editor (`request_model_import`).

use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assets::{
    AssetEntry, AssetKind, collect_entity_asset_refs, entities_using_asset,
};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::model_thumbnails::{ModelThumbnailCache, THUMBNAIL_SIZE, ThumbnailState};
use crate::editor::theme;

use super::sidebar_left::RemoveAssetDraft;
use super::widgets;

const CARD_SIZE: f32 = 104.0;

/// Categorías de la biblioteca de modelos. Las claves son las que normaliza el
/// motor en `normalize_model_library_category`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelCategory {
    Character,
    Environment,
    Object,
    Weapon,
    Projectile,
    Animal,
    Creature,
}

const MODEL_CATEGORIES: [ModelCategory; 7] = [
    ModelCategory::Character,
    ModelCategory::Environment,
    ModelCategory::Object,
    ModelCategory::Weapon,
    ModelCategory::Projectile,
    ModelCategory::Animal,
    ModelCategory::Creature,
];

impl ModelCategory {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::Environment => "environment",
            Self::Object => "object",
            Self::Weapon => "weapon",
            Self::Projectile => "projectile",
            Self::Animal => "animal",
            Self::Creature => "creature",
        }
    }

    /// English source text for `tr` (already present in the UI catalog).
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Character => "Characters",
            Self::Environment => "Environment",
            Self::Object => "Objects",
            Self::Weapon => "Weapons",
            Self::Projectile => "Projectiles",
            Self::Animal => "Animals",
            Self::Creature => "Creatures",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Character => icons::USER,
            Self::Environment => icons::TREE,
            Self::Object => icons::CUBE,
            Self::Weapon => icons::SHIELD,
            Self::Projectile => icons::CIRCLE,
            Self::Animal => icons::PAW_PRINT,
            Self::Creature => icons::ALIEN,
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        MODEL_CATEGORIES
            .into_iter()
            .find(|category| category.key() == key)
    }

    /// Visible category of a model. Legacy models without a valid category are
    /// grouped as `Object`, the same fallback the engine's entity selector uses.
    pub(crate) fn of(entry: &AssetEntry) -> Self {
        rai_engine_3d::ipc::normalize_model_library_category(entry.category.as_deref())
            .as_deref()
            .and_then(Self::from_key)
            .unwrap_or(Self::Object)
    }
}

/// Keeps the persisted tab inside the category list if it ever goes stale.
fn selected_tab(tab: usize) -> usize {
    tab.min(MODEL_CATEGORIES.len() - 1)
}

/// Models shown in a category: global ones plus those of the active scene,
/// matching the sidebar list (other scenes are handled by «Load from another
/// scene»).
fn models_in_category(
    models: &[AssetEntry],
    category: ModelCategory,
    active_scene_id: u64,
) -> Vec<&AssetEntry> {
    models
        .iter()
        .filter(|model| model.is_visible_in_scene(active_scene_id))
        .filter(|model| ModelCategory::of(model) == category)
        .collect()
}

fn state_badge(
    state: Option<&str>,
    locale: Locale,
) -> Option<(&'static str, egui::Color32, &'static str)> {
    match state {
        Some("importing") => Some((
            icons::CLOCK,
            theme::ACCENT,
            tr(locale, "Loading model… wait before using it"),
        )),
        Some("baking_tiers") => Some((
            icons::CLOCK,
            theme::INFO,
            tr(locale, "Baking texture tiers..."),
        )),
        Some("failed") => Some((icons::WARNING, theme::DANGER, tr(locale, "Import failed"))),
        _ => None,
    }
}

pub(crate) fn truncated_name(name: &str) -> String {
    const MAX_CHARS: usize = 14;
    if name.chars().count() > MAX_CHARS {
        format!("{}…", name.chars().take(MAX_CHARS - 1).collect::<String>())
    } else {
        name.to_string()
    }
}

/// States that keep a model busy: the card shows its loader in place of the
/// thumbnail placeholder.
fn card_is_loading(state: Option<&str>) -> bool {
    matches!(state, Some("importing" | "baking_tiers"))
}

/// Deleting stays blocked while the model is importing or baking tiers, the
/// same rule the old Resources list applied to busy models.
fn card_can_delete(state: Option<&str>) -> bool {
    !card_is_loading(state)
}

/// Localized category label for a tooltip: known library categories use
/// their tab title; anything else (e.g. `player`) keeps its engine key.
fn category_label(locale: Locale, category: &str) -> String {
    if category == "player" {
        return tr(locale, "Characters").to_string();
    }
    match rai_engine_3d::ipc::normalize_model_library_category(Some(category))
        .as_deref()
        .and_then(ModelCategory::from_key)
    {
        Some(category) => tr(locale, category.title()).to_string(),
        None => category.to_string(),
    }
}

/// Tooltip that blocks deleting an in-use asset: names each using entity
/// with its category (first five, then a `+N more` count) and says to delete
/// that entity first.
pub(crate) fn in_use_tooltip(locale: Locale, usage: &[(String, String)]) -> String {
    const MAX_LISTED: usize = 5;
    let mut listed: Vec<String> = usage
        .iter()
        .take(MAX_LISTED)
        .map(|(name, category)| format!("{name} ({})", category_label(locale, category)))
        .collect();
    if usage.len() > MAX_LISTED {
        let extra = tr(locale, "+{n} more").replace("{n}", &(usage.len() - MAX_LISTED).to_string());
        listed.push(extra);
    }
    tr(
        locale,
        "In use by: {entities}. Delete the entity using it first to delete this asset.",
    )
    .replace("{entities}", &listed.join(", "))
}

/// Tooltip of a model card: the full name (the card label may truncate it) and
/// the state hint. The path is left out on purpose: it can be very long.
fn model_tooltip(model: &AssetEntry, locale: Locale) -> String {
    let mut tooltip = model.name.clone();
    if let Some((_, _, text)) = state_badge(model.state.as_deref(), locale) {
        tooltip.push('\n');
        tooltip.push_str(text);
    }
    tooltip
}

/// Model card: preview thumbnail (the model icon while it is pending or has no
/// preview), truncated name, a state icon and a subtle delete action. Returns
/// `true` when delete was pressed.
fn model_card(
    ui: &mut egui::Ui,
    model: &AssetEntry,
    locale: Locale,
    thumbnails: &mut ModelThumbnailCache,
    usage: &[(String, String)],
) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(CARD_SIZE, CARD_SIZE), egui::Sense::hover());
    let fill = if response.hovered() {
        egui::Color32::from_white_alpha(12)
    } else {
        egui::Color32::TRANSPARENT
    };
    let painter = ui.painter().clone();
    painter.rect(
        rect,
        egui::CornerRadius::same(8),
        fill,
        egui::Stroke::new(1.0, theme::OUTLINE_SECONDARY),
        egui::StrokeKind::Inside,
    );

    let preview_side = THUMBNAIL_SIZE as f32;
    let preview_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.min.y + 6.0 + preview_side * 0.5),
        egui::vec2(preview_side, preview_side),
    );
    let model_id = model.model_id.as_deref().unwrap_or_default();
    let loading = card_is_loading(model.state.as_deref());
    if let Some(texture) = thumbnails.texture(ui.ctx(), model_id) {
        painter.image(
            texture.id(),
            preview_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else if !loading {
        let pending = matches!(thumbnails.state(model_id), Some(ThumbnailState::Pending));
        painter.text(
            preview_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::CUBE,
            egui::FontId::proportional(26.0),
            if pending {
                theme::TEXT_MUTED
            } else {
                theme::TEXT
            },
        );
    }
    if loading {
        // Loader inside this card while the model imports or bakes its tiers.
        // A child UI keeps it out of the grid flow: allocating it in the parent
        // row reflowed the cards while loading.
        let spinner_rect =
            egui::Rect::from_center_size(preview_rect.center(), egui::vec2(22.0, 22.0));
        let mut overlay = ui.new_child(egui::UiBuilder::new().max_rect(spinner_rect).layout(
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
        ));
        overlay.add(egui::Spinner::new().size(22.0));
    }

    painter.text(
        egui::pos2(rect.center().x, rect.max.y - 18.0),
        egui::Align2::CENTER_CENTER,
        truncated_name(&model.name),
        egui::FontId::proportional(10.5),
        theme::TEXT,
    );

    let badge = state_badge(model.state.as_deref(), locale);
    // The loader already shows the state while importing/baking: no extra
    // clock icon on the card.
    if !loading && let Some((icon, color, _)) = badge {
        painter.text(
            egui::pos2(rect.center().x, rect.max.y - 7.0),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(9.0),
            color,
        );
    }

    let _ = response.on_hover_text(model_tooltip(model, locale));

    // Subtle delete action in the top-right corner, clear of the thumbnail and
    // the name. Disabled while the model is busy, as in the old Resources list.
    let delete_side = 18.0;
    let delete_rect = egui::Rect::from_min_size(
        egui::pos2(rect.max.x - delete_side - 2.0, rect.min.y + 2.0),
        egui::vec2(delete_side, delete_side),
    );
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(delete_rect)
            .layout(egui::Layout::centered_and_justified(
                egui::Direction::TopDown,
            ))
            .id_salt((
                "model_card_delete",
                model.model_id.as_deref().unwrap_or(model.path.as_str()),
            )),
    );
    // In use by a world entity: deleting would orphan it, so the trash stays
    // disabled and its tooltip names the entity (and category) to remove.
    let busy = !card_can_delete(model.state.as_deref());
    let can_delete = !busy && usage.is_empty();
    let hint = if busy {
        tr(locale, "Wait until the model finishes loading").to_string()
    } else if !usage.is_empty() {
        in_use_tooltip(locale, usage)
    } else {
        tr(locale, "Remove asset").to_string()
    };
    let response = overlay
        .add_enabled_ui(can_delete, |ui| {
            widgets::icon_action_response(ui, icons::TRASH, delete_side, theme::DANGER)
        })
        .inner;
    let response = if can_delete {
        response.on_hover_text(hint)
    } else {
        response.on_disabled_hover_text(hint)
    };
    response.clicked()
}

fn import_model_into_category(app: &mut EditorApp, category: ModelCategory) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Modelo 3D", AssetKind::Model.extensions())
        .pick_file()
    else {
        return;
    };
    let path_text = path.to_string_lossy().to_string();
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("modelo")
        .to_string();
    app.request_model_import(path_text, name, Some(category.key().to_string()));
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let active_scene_id = app.scenes.active_scene_id;
    let importing_models = app.assets.models_importing();
    let mut tab = selected_tab(app.left_sidebar.model_library_tab);
    let mut import_category = None;
    let mut open_load_from_scene: Option<ModelCategory> = None;
    let mut remove_model: Option<(String, String)> = None;
    // Espejo editor-side de las entidades del mundo (ya mantenido en
    // `project_state`): bloquea el borrado de modelos en uso.
    let entity_refs = collect_entity_asset_refs(&app.project_state, app.selected_entity.as_ref());

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ui, |ui| {
            let tab_width =
                ((ui.available_width() - ui.spacing().item_spacing.x * 6.0) / 7.0).max(60.0);
            ui.horizontal(|ui| {
                for (index, category) in MODEL_CATEGORIES.iter().enumerate() {
                    if widgets::modal_tab_icon_sized(
                        ui,
                        category.icon(),
                        tr(locale, category.title()),
                        tab == index,
                        tab_width,
                    ) {
                        tab = index;
                    }
                }
            });
            ui.add_space(10.0);

            let category = MODEL_CATEGORIES[tab];
            let filtered = models_in_category(&app.assets.models, category, active_scene_id);
            // Lazy previews: at most a small budget per frame, cached by model.
            for command in app
                .model_thumbnails
                .pump(&app.assets.models, filtered.iter().copied())
            {
                app.send_engine(command);
            }
            ui.horizontal(|ui| {
                widgets::modal_title(
                    ui,
                    &format!("{} {}", category.icon(), tr(locale, category.title())),
                );
                widgets::tiny(ui, &filtered.len().to_string());
                // Cada pestaña trae los modelos de esa categoría desde otra escena.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::STACK,
                        tr(locale, "Load from another scene"),
                        widgets::ModalButtonStyle::Secondary,
                        190.0,
                        !importing_models,
                    ) {
                        open_load_from_scene = Some(category);
                    }
                });
            });
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .id_salt("model_library_cards")
                .max_height(ui.available_height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        // Import action first: it keeps a stable position at the
                        // top of the grid and stays reachable without scrolling
                        // past a long model list.
                        if widgets::action_card_stacked(
                            ui,
                            icons::PLUS,
                            tr(locale, "Import in"),
                            tr(locale, "this category"),
                            widgets::ModalButtonStyle::Primary,
                            egui::vec2(CARD_SIZE, CARD_SIZE),
                            true,
                        ) {
                            import_category = Some(category);
                        }
                        for model in &filtered {
                            let usage = entities_using_asset(&entity_refs, model);
                            if model_card(ui, model, locale, &mut app.model_thumbnails, &usage) {
                                remove_model = Some((model.path.clone(), model.name.clone()));
                            }
                        }
                    });
                    if filtered.is_empty() {
                        ui.add_space(6.0);
                        widgets::note(ui, tr(locale, "No models in this category"));
                    }
                });
        });

    app.left_sidebar.model_library_tab = tab;

    if let Some((path, name)) = remove_model {
        // Same confirmation flow as the old Resources list: the native
        // RemoveAsset modal sends `remove_model_asset` after confirming.
        app.left_sidebar.pending_remove_asset = Some(RemoveAssetDraft {
            kind: AssetKind::Model,
            path,
            name,
        });
    }

    if let Some(category) = import_category {
        import_model_into_category(app, category);
    }
    if open_load_from_scene.is_some() {
        // The overlay lives in the main viewport, so the native modal closes
        // before opening it. The category scopes the scene list to this tab.
        app.left_sidebar.load_from_scene_category =
            open_load_from_scene.map(|category| category.key().to_string());
        app.left_sidebar.model_library_open = false;
        app.send_engine(json!({ "cmd": "get_models_list" }));
        app.left_sidebar.load_from_scene_open = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(name: &str, category: Option<&str>, scene_id: Option<u32>) -> AssetEntry {
        AssetEntry {
            name: name.to_string(),
            path: format!("model_{name}"),
            model_id: Some(format!("model_{name}")),
            asset: None,
            category: category.map(str::to_string),
            state: Some("ready".to_string()),
            scene_id,
        }
    }

    #[test]
    fn categories_roundtrip_through_their_engine_keys() {
        for category in MODEL_CATEGORIES {
            assert_eq!(ModelCategory::from_key(category.key()), Some(category));
        }
        assert_eq!(ModelCategory::from_key("player"), None);
    }

    #[test]
    fn model_category_uses_engine_normalization_and_falls_back_to_object() {
        assert_eq!(
            ModelCategory::of(&model("hero", Some("character"), None)),
            ModelCategory::Character
        );
        assert_eq!(
            ModelCategory::of(&model("legacy", Some("player"), None)),
            ModelCategory::Object
        );
        assert_eq!(
            ModelCategory::of(&model("none", None, None)),
            ModelCategory::Object
        );
    }

    #[test]
    fn category_grid_filters_by_category_and_active_scene() {
        let models = vec![
            model("hero", Some("character"), None),
            model("npc", Some("character"), Some(1)),
            model("other", Some("character"), Some(2)),
            model("tree", Some("environment"), Some(1)),
        ];
        let names: Vec<&str> = models_in_category(&models, ModelCategory::Character, 1)
            .iter()
            .map(|model| model.name.as_str())
            .collect();
        assert_eq!(names, ["hero", "npc"]);
    }

    #[test]
    fn tab_index_clamps_to_the_last_category() {
        assert_eq!(selected_tab(0), 0);
        assert_eq!(
            selected_tab(MODEL_CATEGORIES.len() - 1),
            MODEL_CATEGORIES.len() - 1
        );
        assert_eq!(selected_tab(99), MODEL_CATEGORIES.len() - 1);
    }

    #[test]
    fn every_category_has_its_own_tab_icon() {
        let mut seen: Vec<&str> = Vec::new();
        for category in MODEL_CATEGORIES {
            let icon = category.icon();
            assert!(!icon.is_empty(), "categoría sin icono: {category:?}");
            assert!(!seen.contains(&icon), "icono repetido: {icon}");
            seen.push(icon);
        }
    }

    #[test]
    fn card_loader_covers_importing_and_baking_states() {
        assert!(card_is_loading(Some("importing")));
        assert!(card_is_loading(Some("baking_tiers")));
        for state in [None, Some("ready"), Some("failed")] {
            assert!(!card_is_loading(state));
        }
    }

    #[test]
    fn delete_is_blocked_while_the_card_is_loading() {
        assert!(!card_can_delete(Some("importing")));
        assert!(!card_can_delete(Some("baking_tiers")));
        for state in [None, Some("ready"), Some("failed")] {
            assert!(card_can_delete(state));
        }
    }

    #[test]
    fn in_use_tooltip_names_entity_and_category_in_en_and_es() {
        let usage = vec![("Hero".to_string(), "character".to_string())];
        let en = in_use_tooltip(Locale::parse("en"), &usage);
        assert!(en.contains("Hero (Characters)"), "{en}");
        assert!(en.contains("Delete the entity using it first"), "{en}");

        let es = in_use_tooltip(Locale::parse("es"), &usage);
        assert!(es.contains("Hero (Personajes)"), "{es}");
        assert!(
            es.contains("Elimina primero la entidad que lo utiliza"),
            "{es}"
        );
        assert!(es.contains("borrar este asset"), "{es}");
    }

    #[test]
    fn in_use_tooltip_lists_five_entities_then_counts_the_rest() {
        let usage: Vec<(String, String)> = (1..=7)
            .map(|n| (format!("Entity{n}"), "object".to_string()))
            .collect();
        let tooltip = in_use_tooltip(Locale::parse("en"), &usage);
        assert!(tooltip.contains("Entity1 (Objects)"), "{tooltip}");
        assert!(tooltip.contains("Entity5 (Objects)"), "{tooltip}");
        assert!(!tooltip.contains("Entity6"), "{tooltip}");
        assert!(tooltip.contains("+2 more"), "{tooltip}");

        let es = in_use_tooltip(Locale::parse("es"), &usage);
        assert!(es.contains("+2 más"), "{es}");
    }

    #[test]
    fn card_tooltip_shows_the_full_name_and_never_the_path() {
        let mut entry = model(
            "a_very_long_model_name_the_card_truncates",
            Some("object"),
            None,
        );
        entry.path =
            "C:/models/deep/folder/a_very_long_model_name_the_card_truncates.glb".to_string();
        entry.state = Some("failed".to_string());
        let tooltip = model_tooltip(&entry, Locale::default());
        assert!(tooltip.contains(&entry.name));
        assert!(!tooltip.contains("C:/models"));
        assert!(tooltip.contains(tr(Locale::default(), "Import failed")));
    }
}
