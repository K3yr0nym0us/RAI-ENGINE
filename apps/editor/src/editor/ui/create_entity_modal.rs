//! Ventana nativa «Crear entidad».
//!
//! Sustituye a los acordeones del sidebar: un único botón abre esta ventana,
//! con las pestañas por categoría y la rejilla de tarjetas de recursos que
//! tenía el combo de cada acordeón. El diseño copia la biblioteca de modelos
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
use super::sidebar_left::{EntityKind, create_entity};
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

fn truncated_name(name: &str) -> String {
    const MAX_CHARS: usize = 14;
    if name.chars().count() > MAX_CHARS {
        format!("{}…", name.chars().take(MAX_CHARS - 1).collect::<String>())
    } else {
        name.to_string()
    }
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
    if let Some((_, _, text)) = blocked_state(card, locale) {
        tooltip.push('\n');
        tooltip.push_str(text);
    }
    if card.can_create {
        tooltip.push('\n');
        tooltip.push_str(&format!(
            "{} — {}",
            create_label(card.kind, context, locale),
            create_tooltip(card.kind, context, locale)
        ));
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

    let clicked = card.can_create && response.clicked();
    let _ = response.on_hover_text(card_tooltip(card, context, locale));

    clicked
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let context = app.cli.context;
    let active_scene_id = app.scenes.active_scene_id;
    let catalog = entity_kind_catalog(context);
    let mut tab = selected_tab(app.left_sidebar.create_entity_tab, catalog.len());
    let mut picked: Option<(EntityKind, String)> = None;

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ui, |ui| {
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
                                        picked = Some((card.kind, card.asset_path.clone()));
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

    if let Some((kind, asset)) = picked {
        // Misma acción que el botón del antiguo acordeón: en 3D arranca la
        // colocación con ghost en el viewport; en 2D carga la entidad. La
        // ventana se cierra al crear (el host la retira al ver el flag bajo).
        create_entity(app, kind, asset);
        app.left_sidebar.create_entity_open = false;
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
            asset_path: "model_hero".to_string(),
            asset_name: "Hero".to_string(),
            load_state,
            is_loading: matches!(load_state, widgets::ResourceState::Loading),
            can_create: load_state == widgets::ResourceState::Ready,
            thumbnail,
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
