//! Ventana nativa «Crear entidad».
//!
//! Un único botón abre esta ventana, con pestañas por categoría y una rejilla
//! de tarjetas de recursos como la de la biblioteca de modelos
//! (`model_library_modal`): tarjetas de 104 px con miniatura de 64 px, nombre
//! truncado y loader/badge de estado. Al hacer clic en una tarjeta lista se
//! crea la entidad desde ese recurso (ghost en 3D, carga directa en 2D, vía
//! `sidebar_left::create_entity`) y la ventana se cierra; la X solo cierra.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::context::ProjectContext;
use crate::editor::i18n::tr;
use crate::editor::model_thumbnails::{ModelThumbnailCache, THUMBNAIL_SIZE, ThumbnailState};
use crate::editor::theme;

use super::sidebar_left::entities::{
    CreateEntityCard, ThumbnailSource, assets_for_kind, create_entity_cards, create_label,
    create_tooltip, entity_kind_catalog,
};
use super::sidebar_left::{CreateEntityPackView, EntityKind, create_entity};
use super::truncated_name;
use super::widgets;

/// Misma huella que las tarjetas de la biblioteca de modelos.
const CARD_SIZE: f32 = 104.0;

/// Nominal gap between cards (px); the applied horizontal gap is
/// space-evenly distributed by [`grid_gutters`], the vertical gap stays nominal.
const GRID_GAP: f32 = 8.0;

/// Uniform grid gutters for `available_width`: as many `card_width` cards as
/// fit with at least `nominal_gap` between them, then the leftover width is
/// distributed space-evenly, so both side gutters and every inter-card gap
/// equal `gap_x` (`cols * card_width + (cols + 1) * gap_x == available_width`
/// whenever the width fits a card). Widths below one card still give one
/// column with a zero gap (the card overflows/clips, as before).
pub(crate) fn grid_gutters(
    available_width: f32,
    card_width: f32,
    nominal_gap: f32,
) -> (usize, f32) {
    let nominal_gap = nominal_gap.max(0.0);
    if !available_width.is_finite()
        || available_width <= 0.0
        || !card_width.is_finite()
        || card_width <= 0.0
    {
        return (1, 0.0);
    }
    let cols =
        (((available_width + nominal_gap) / (card_width + nominal_gap)).floor() as usize).max(1);
    let gap_x = ((available_width - cols as f32 * card_width) / (cols as f32 + 1.0)).max(0.0);
    (cols, gap_x)
}

/// Keeps the persisted tab inside the category catalog if it ever goes stale.
fn selected_tab(tab: usize, catalog_len: usize) -> usize {
    tab.min(catalog_len.saturating_sub(1))
}

/// Badge/tooltip text for a card that cannot be used yet. Ready cards have
/// none (the create action text takes its place in the tooltip).
fn blocked_state(
    card: &CreateEntityCard,
    locale: Locale,
) -> Option<(&'static str, egui::Color32, &'static str)> {
    match card.load_state {
        widgets::ResourceState::Failed => {
            Some((icons::WARNING, theme::DANGER, tr(locale, "Import failed")))
        }
        widgets::ResourceState::Loading => Some((
            icons::CLOCK,
            theme::ACCENT,
            tr(locale, "Loading model… wait before using it"),
        )),
        widgets::ResourceState::Ready => None,
    }
}

/// Tooltip of an entity card: the full name (the card label may truncate it),
/// the blocking state if any, and the creation action the click performs.
fn card_tooltip(card: &CreateEntityCard, context: ProjectContext, locale: Locale) -> String {
    let mut tooltip = card.asset_name.clone();
    if card.is_pack {
        tooltip.push('\n');
        tooltip.push_str(tr(locale, "Pack"));
    }
    if let Some((_, _, text)) = blocked_state(card, locale) {
        tooltip.push('\n');
        tooltip.push_str(text);
    }
    if card.can_create && !card.is_pack {
        tooltip.push('\n');
        tooltip.push_str(&format!(
            "{} — {}",
            create_label(card.kind, context, locale),
            create_tooltip(card.kind, context, locale)
        ));
    } else if card.is_pack {
        tooltip.push('\n');
        tooltip.push_str(tr(locale, "Open pack"));
    }
    tooltip
}

/// Entity card: model thumbnail (the category glyph while the preview is
/// pending or the resource has none), truncated name and a state badge.
/// Returns `true` when a ready card was clicked.
fn entity_card(
    ui: &mut egui::Ui,
    card: &CreateEntityCard,
    kind_color: egui::Color32,
    context: ProjectContext,
    locale: Locale,
    thumbnails: &mut ModelThumbnailCache,
) -> bool {
    let sense = if card.can_create {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(CARD_SIZE, CARD_SIZE), sense);
    let response = if card.can_create {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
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
    let mut painted_texture = false;
    if let ThumbnailSource::Model(model_id) = &card.thumbnail
        && let Some(texture) = thumbnails.texture(ui.ctx(), model_id)
    {
        painter.image(
            texture.id(),
            preview_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        painted_texture = true;
    }
    if !painted_texture && !card.is_loading {
        let (glyph, color) = match &card.thumbnail {
            ThumbnailSource::Model(model_id)
                if matches!(thumbnails.state(model_id), Some(ThumbnailState::Pending)) =>
            {
                (icons::CUBE, theme::TEXT_MUTED)
            }
            ThumbnailSource::Model(_) => (icons::CUBE, kind_color),
            ThumbnailSource::Icon(icon) => (*icon, kind_color),
        };
        painter.text(
            preview_rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            egui::FontId::proportional(26.0),
            color,
        );
    }
    if card.is_loading {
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
        truncated_name(&card.asset_name),
        egui::FontId::proportional(10.5),
        theme::TEXT,
    );

    // The loader already shows the state while importing/baking: no extra
    // clock icon on the card.
    if !card.is_loading
        && let Some((icon, color, _)) = blocked_state(card, locale)
    {
        painter.text(
            egui::pos2(rect.center().x, rect.max.y - 7.0),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(9.0),
            color,
        );
    }

    if card.is_pack {
        let badge = tr(locale, "Pack");
        let font = egui::FontId::proportional(9.0);
        let galley = painter.layout_no_wrap(badge.to_string(), font, theme::TEXT);
        let pad = egui::vec2(5.0, 2.0);
        let badge_rect = egui::Rect::from_min_size(
            egui::pos2(
                rect.max.x - galley.size().x - pad.x * 2.0 - 4.0,
                rect.min.y + 4.0,
            ),
            galley.size() + pad * 2.0,
        );
        painter.rect(
            badge_rect,
            egui::CornerRadius::same(4),
            theme::PANEL_BG,
            egui::Stroke::new(1.0, theme::OUTLINE_SECONDARY),
            egui::StrokeKind::Inside,
        );
        painter.galley(badge_rect.left_top() + pad, galley, theme::TEXT);
    }

    let clicked = card.can_create && response.clicked();
    let _ = response.on_hover_text(card_tooltip(card, context, locale));

    clicked
}

fn load_pack_part_cards(
    assets: &crate::editor::assets::AssetLists,
    pack: &CreateEntityPackView,
) -> Result<Vec<CreateEntityCard>, String> {
    if let Some(manifest_path) =
        rai_engine_3d::assets::bundled_environment_models::pack_manifest_path(&pack.model_id)
    {
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|err| format!("Failed to read pack manifest: {err}"))?;
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|err| format!("Invalid pack manifest: {err}"))?;
        let parts = value
            .get("parts")
            .and_then(|part| part.as_array())
            .ok_or_else(|| "Invalid pack manifest: missing parts".to_string())?;
        let base_dir = manifest_path
            .parent()
            .ok_or_else(|| "Invalid pack manifest path".to_string())?;
        let mut cards = Vec::new();
        for part in parts {
            let name = part
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .trim();
            let file = part
                .get("file")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .trim();
            if name.is_empty()
                || file.is_empty()
                || file.contains("..")
                || file.contains('/')
                || file.contains('\\')
            {
                continue;
            }
            let full_path = base_dir.join(file);
            cards.push(CreateEntityCard {
                kind: pack.kind,
                asset: full_path.to_string_lossy().into_owned(),
                asset_name: name.to_string(),
                load_state: widgets::ResourceState::Ready,
                is_loading: false,
                can_create: true,
                thumbnail: ThumbnailSource::Icon(icons::CUBE),
                is_pack: false,
            });
        }
        return Ok(cards);
    }

    let parts = assets.pack_parts(&pack.model_id);
    if parts.is_empty() {
        return Err("Pack parts not found".to_string());
    }
    Ok(parts
        .iter()
        .map(|part| {
            let entry = assets
                .models
                .iter()
                .find(|model| model.model_id.as_deref() == Some(part.model_id.as_str()));
            let load_state = match entry.and_then(|model| model.state.as_deref()) {
                Some("failed") => widgets::ResourceState::Failed,
                Some("importing") => widgets::ResourceState::Loading,
                _ if entry.is_some_and(|model| !model.is_selectable()) => {
                    widgets::ResourceState::Loading
                }
                _ => widgets::ResourceState::Ready,
            };
            let asset_name = if part.name.trim().is_empty() {
                entry
                    .map(|model| model.name.clone())
                    .unwrap_or_else(|| part.model_id.clone())
            } else {
                part.name.clone()
            };
            CreateEntityCard {
                kind: pack.kind,
                asset: part.model_id.clone(),
                asset_name,
                load_state,
                is_loading: entry.is_some_and(|model| {
                    matches!(model.state.as_deref(), Some("importing" | "baking_tiers"))
                }),
                can_create: load_state == widgets::ResourceState::Ready,
                thumbnail: ThumbnailSource::Model(part.model_id.clone()),
                is_pack: false,
            }
        })
        .collect())
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let context = app.cli.context;
    let active_scene_id = app.scenes.active_scene_id;
    let catalog = entity_kind_catalog(context);
    let mut tab = selected_tab(app.left_sidebar.create_entity_tab, catalog.len());
    let mut picked: Option<(EntityKind, String)> = None;
    let mut open_pack: Option<CreateEntityPackView> = None;
    let mut close_pack = false;

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ui, |ui| {
            if let Some(pack) = app.left_sidebar.create_entity_open_pack.clone() {
                ui.horizontal(|ui| {
                    if widgets::modal_button(
                        ui,
                        icons::ARROW_LEFT,
                        tr(locale, "Back"),
                        widgets::ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        close_pack = true;
                    }
                    widgets::modal_title(ui, &format!("{} {}", icons::CUBE, pack.name));
                });
                ui.add_space(10.0);

                let part_cards_result = load_pack_part_cards(&app.assets, &pack);
                let part_cards = part_cards_result.as_ref().ok().cloned().unwrap_or_default();
                if context.is_3d() {
                    let visible_ids: Vec<String> = part_cards
                        .iter()
                        .filter_map(|card| match &card.thumbnail {
                            ThumbnailSource::Model(model_id) => Some(model_id.clone()),
                            ThumbnailSource::Icon(_) => None,
                        })
                        .collect();
                    let commands = {
                        let models = &app.assets.models;
                        let visible: Vec<&crate::editor::assets::AssetEntry> = models
                            .iter()
                            .filter(|model| {
                                model.model_id.as_deref().is_some_and(|model_id| {
                                    visible_ids.iter().any(|wanted| wanted == model_id)
                                })
                            })
                            .collect();
                        app.model_thumbnails.pump(models, visible)
                    };
                    for command in commands {
                        app.send_engine(command);
                    }
                }
                let kind_color = catalog
                    .iter()
                    .find(|entry| entry.kind == pack.kind)
                    .map(|entry| entry.color)
                    .unwrap_or(theme::INFO);

                egui::ScrollArea::vertical()
                    .id_salt("create_entity_pack_cards")
                    .max_height(ui.available_height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let (_cols, gap_x) =
                            grid_gutters(ui.available_width(), CARD_SIZE, GRID_GAP);
                        let margin_x = gap_x as i8;
                        egui::Frame::new()
                            .inner_margin(egui::Margin {
                                left: margin_x,
                                right: margin_x,
                                top: GRID_GAP as i8,
                                bottom: GRID_GAP as i8,
                            })
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(gap_x, GRID_GAP);
                                    for card in &part_cards {
                                        if entity_card(
                                            ui,
                                            card,
                                            kind_color,
                                            context,
                                            locale,
                                            &mut app.model_thumbnails,
                                        ) {
                                            picked = Some((card.kind, card.asset.clone()));
                                        }
                                    }
                                });
                                if let Err(err) = &part_cards_result {
                                    ui.add_space(6.0);
                                    widgets::note(
                                        ui,
                                        &format!("{}: {err}", tr(locale, "Could not load pack")),
                                    );
                                } else if part_cards.is_empty() {
                                    ui.add_space(6.0);
                                    widgets::note(ui, tr(locale, "This pack has no usable parts."));
                                }
                            });
                    });
                return;
            }

            let tab_count = catalog.len() as f32;
            let tab_width = ((ui.available_width()
                - ui.spacing().item_spacing.x * (tab_count - 1.0))
                / tab_count)
                .max(60.0);
            ui.horizontal(|ui| {
                for (index, category) in catalog.iter().enumerate() {
                    if widgets::modal_tab_icon_sized(
                        ui,
                        category.icon,
                        tr(locale, category.title_source),
                        tab == index,
                        tab_width,
                    ) {
                        tab = index;
                    }
                }
            });
            ui.add_space(10.0);

            let category = catalog[tab];
            let tab_cards = create_entity_cards(&app.assets, context, &category, active_scene_id);
            if context.is_3d() {
                // Lazy previews for the visible category, as in the model
                // library: at most a small budget per frame, cached by model.
                // The textures are uploaded into this window's egui context
                // (the `texture` call in `entity_card`).
                let visible = assets_for_kind(&app.assets, context, category.kind, active_scene_id);
                for command in app
                    .model_thumbnails
                    .pump(&app.assets.models, visible.iter().copied())
                {
                    app.send_engine(command);
                }
            }
            ui.horizontal(|ui| {
                widgets::modal_title(
                    ui,
                    &format!("{} {}", category.icon, tr(locale, category.title_source)),
                );
                widgets::tiny(ui, &tab_cards.len().to_string());
            });
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .id_salt("create_entity_cards")
                .max_height(ui.available_height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Measured inside the scroll area, so any scrollbar
                    // reserve is already subtracted from this width; the
                    // gutters are recomputed every frame (no cached columns).
                    let (_cols, gap_x) = grid_gutters(ui.available_width(), CARD_SIZE, GRID_GAP);
                    // egui `Margin` is i8 px: truncating `gap_x` keeps each
                    // side gutter within 1 px of the inter-card gap and can
                    // never overflow the inner width (which would wrap early).
                    let margin_x = gap_x as i8;
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: margin_x,
                            right: margin_x,
                            top: GRID_GAP as i8,
                            bottom: GRID_GAP as i8,
                        })
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(gap_x, GRID_GAP);
                                for card in &tab_cards {
                                    if entity_card(
                                        ui,
                                        card,
                                        category.color,
                                        context,
                                        locale,
                                        &mut app.model_thumbnails,
                                    ) {
                                        if card.is_pack && context.is_3d() {
                                            open_pack = Some(CreateEntityPackView {
                                                model_id: card.asset.clone(),
                                                name: card.asset_name.clone(),
                                                kind: card.kind,
                                            });
                                        } else {
                                            picked = Some((card.kind, card.asset.clone()));
                                        }
                                    }
                                }
                            });
                            if tab_cards.is_empty() {
                                ui.add_space(6.0);
                                widgets::note(ui, tr(locale, "Load assets first in “Resources”."));
                            }
                        });
                });
        });

    app.left_sidebar.create_entity_tab = tab;
    if close_pack {
        app.left_sidebar.create_entity_open_pack = None;
    }
    if let Some(pack) = open_pack {
        app.left_sidebar.create_entity_open_pack = Some(pack);
    }

    if let Some((kind, asset)) = picked {
        // En 3D arranca la colocación con ghost en el viewport; en 2D carga la
        // entidad. La ventana se cierra al crear (el host la retira al ver el
        // flag bajo).
        create_entity(app, kind, asset);
        app.left_sidebar.create_entity_open = false;
        app.left_sidebar.create_entity_open_pack = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::context::ProjectType;

    fn card(
        kind: EntityKind,
        load_state: widgets::ResourceState,
        thumbnail: ThumbnailSource,
    ) -> CreateEntityCard {
        CreateEntityCard {
            kind,
            asset: "model_hero".to_string(),
            asset_name: "Hero".to_string(),
            load_state,
            is_loading: matches!(load_state, widgets::ResourceState::Loading),
            can_create: load_state == widgets::ResourceState::Ready,
            thumbnail,
            is_pack: false,
        }
    }

    #[test]
    fn tab_index_clamps_to_the_catalog() {
        assert_eq!(selected_tab(0, 7), 0);
        assert_eq!(selected_tab(6, 7), 6);
        assert_eq!(selected_tab(99, 7), 6);
        assert_eq!(selected_tab(99, 4), 3);
        assert_eq!(selected_tab(3, 0), 0);
    }

    #[test]
    fn grid_gutters_distribute_the_leftover_space_evenly() {
        // Modal width 720 minus the 16 px panel margins on both sides.
        let (cols, gap_x) = grid_gutters(688.0, CARD_SIZE, GRID_GAP);
        assert_eq!(cols, 6);
        assert!((gap_x - 64.0 / 7.0).abs() < 1e-4, "gap_x={gap_x}");

        // Smallest width whose evenly distributed gap reaches the nominal 8 px.
        let (cols, gap_x) = grid_gutters(232.0, CARD_SIZE, GRID_GAP);
        assert_eq!(cols, 2);
        assert!((gap_x - GRID_GAP).abs() < 1e-4, "gap_x={gap_x}");

        // Invariant: cards + (cols + 1) equal gutters fill the width exactly.
        for width in [104.0, 120.0, 232.0, 500.0, 688.0, 1200.0] {
            let (cols, gap_x) = grid_gutters(width, CARD_SIZE, GRID_GAP);
            let total = cols as f32 * CARD_SIZE + (cols as f32 + 1.0) * gap_x;
            assert!((total - width).abs() < 1e-3, "width={width} total={total}");
        }
    }

    #[test]
    fn grid_gutters_center_a_single_card_and_never_go_negative() {
        // One card: both side gutters are half the leftover width.
        let (cols, gap_x) = grid_gutters(120.0, CARD_SIZE, GRID_GAP);
        assert_eq!(cols, 1);
        assert!((gap_x - 8.0).abs() < 1e-4, "gap_x={gap_x}");

        let (cols, gap_x) = grid_gutters(200.0, CARD_SIZE, GRID_GAP);
        assert_eq!(cols, 1);
        assert!((gap_x - 48.0).abs() < 1e-4, "gap_x={gap_x}");

        // Below one card: still one column, gap clamped at zero.
        for width in [80.0, 0.0] {
            let (cols, gap_x) = grid_gutters(width, CARD_SIZE, GRID_GAP);
            assert_eq!(cols, 1, "width={width}");
            assert_eq!(gap_x, 0.0, "width={width}");
        }
    }

    #[test]
    fn tooltip_names_the_asset_and_the_create_action_only_when_ready() {
        let context_3d = ProjectContext::new(ProjectType::ThreeD, None);
        let ready = card(
            EntityKind::Character,
            widgets::ResourceState::Ready,
            ThumbnailSource::Model("model_hero".to_string()),
        );
        let tooltip = card_tooltip(&ready, context_3d, Locale::default());
        assert!(tooltip.contains("Hero"), "{tooltip}");
        assert!(tooltip.contains("Create character from model"), "{tooltip}");
        assert!(tooltip.contains("selected model"), "{tooltip}");
        assert!(!tooltip.contains("model_hero"), "{tooltip}");

        let failed = card(
            EntityKind::Character,
            widgets::ResourceState::Failed,
            ThumbnailSource::Icon(icons::USER),
        );
        let tooltip = card_tooltip(&failed, context_3d, Locale::default());
        assert!(tooltip.contains("Hero"), "{tooltip}");
        assert!(tooltip.contains("Import failed"), "{tooltip}");
        assert!(!tooltip.contains("Create character"), "{tooltip}");
    }
}
