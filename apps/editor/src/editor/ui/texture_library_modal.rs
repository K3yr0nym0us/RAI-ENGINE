//! Native window of the texture library, for 2D and 3D projects: by category,
//! the textures shipped with the engine and the ones the user loads. Same
//! layout as the model library window.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use egui_phosphor::regular as icons;
use rai_engine_core::texture_library::{self, Material, REFERENCE_PREFIX, TERRAIN_LAYERS};
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetKind;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::user_textures::{self, UserTexture};

use super::library_thumbnail;
use super::sidebar_left::RemoveAssetDraft;
use super::sidebar_left::actions::{LeftAction, apply_action};
use super::truncated_name;
use super::widgets;

/// Thumbnails decoded per frame, so scrolling does not stall.
const LOADS_PER_FRAME: usize = 2;
/// How often the files behind the cards are looked at again.
const SCAN_EVERY: Duration = Duration::from_secs(2);
/// Height kept under the grid for the actions of the selected texture.
const FOOTER_HEIGHT: f32 = 56.0;
const BUTTON_WIDTH: f32 = 190.0;

/// Tab title of a category.
fn title(category: &'static str) -> &'static str {
    match category {
        "wood" => "Wood",
        "stone" => "Stone",
        "masonry" => "Masonry",
        "metal" => "Metal",
        "ground" => "Ground",
        "organic" => "Organic",
        other => other,
    }
}

fn icon(category: &str) -> &'static str {
    match category {
        "wood" => icons::TREE,
        "stone" => icons::MOUNTAINS,
        "masonry" => icons::WALL,
        "metal" => icons::WRENCH,
        "ground" => icons::GLOBE_HEMISPHERE_WEST,
        "organic" => icons::LEAF,
        _ => icons::IMAGE,
    }
}

/// Fixed category tabs followed by any extra category discovered in the
/// library folders.
fn category_tabs() -> Vec<&'static str> {
    let mut categories: Vec<&'static str> = user_textures::CATEGORIES.to_vec();
    for material in texture_library::materials() {
        let category: &'static str = &material.category;
        if !categories.contains(&category) {
            categories.push(category);
        }
    }
    categories
}

#[derive(Default)]
pub(crate) struct TextureLibraryState {
    pub(crate) open: bool,
    tab: usize,
    /// `library:<id>` or the file of a user texture.
    selected: Option<String>,
    /// Window the cached previews belong to.
    context: Option<egui::Context>,
    /// By selection value; `None` when the image cannot be decoded.
    previews: HashMap<String, Option<egui::TextureHandle>>,
    scanned: Option<Instant>,
    /// Catalog revision the cached previews were built from.
    revision: u64,
    /// Last frame the window was drawn, to refresh on reopen.
    last_shown: Option<Instant>,
    /// Library ids already copied into the project.
    in_project: Vec<&'static str>,
    /// Last `user_texture_users` of the engine: folder and names.
    engine_users: (String, Vec<String>),
}

impl TextureLibraryState {
    /// Keeps the engine's answer about who draws with a texture.
    pub(crate) fn set_engine_users(&mut self, folder: String, users: Vec<String>) {
        self.engine_users = (folder, users);
    }

    pub(crate) fn engine_users(&self, folder: &str) -> Vec<String> {
        let (asked, users) = &self.engine_users;
        if asked == folder {
            users.clone()
        } else {
            Vec::new()
        }
    }

    pub(crate) fn clear_textures(&mut self) {
        self.previews.clear();
        self.context = None;
        self.scanned = None;
    }

    fn scan(&mut self, project: Option<&Path>, is_3d: bool) {
        if self.scanned.is_some_and(|at| at.elapsed() < SCAN_EVERY) {
            return;
        }
        self.scanned = Some(Instant::now());
        let changed = texture_library::refresh();
        let revision = texture_library::revision();
        if changed || revision != self.revision {
            self.revision = revision;
            self.previews.clear();
        }
        self.in_project = texture_library::materials()
            .iter()
            .filter(|material| {
                let copy = if is_3d {
                    material.project_path()
                } else {
                    material.image_path_2d()
                };
                project.is_some_and(|dir| dir.join(copy).is_file())
            })
            .map(|material| material.id.as_str())
            .collect();
    }
}

enum Pick {
    Select(String),
    /// A user texture, by id, with its name.
    Remove(String, String),
    Import,
    FigureTexture(Option<String>),
    /// What a 2D project does with the selected texture.
    Use(Use2d, String),
}

#[derive(Clone, Copy)]
enum Use2d {
    Background,
    Scene,
    Sprite,
}

pub(crate) fn decode_preview(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    let image = rai_engine_core::assets::image_decode::decode_image_file(Path::new(path))?
        .thumbnail(96, 96)
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ctx.load_texture(
        format!("user_texture_{path}"),
        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

/// Preview of a card, decoded only once the card is on screen.
fn preview(
    ui: &egui::Ui,
    state: &mut TextureLibraryState,
    key: &str,
    loads: &mut usize,
    decode: impl FnOnce(&egui::Context) -> Option<egui::TextureHandle>,
) -> Option<egui::TextureHandle> {
    let card =
        egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::splat(widgets::ASSET_CARD_SIZE));
    if ui.is_rect_visible(card) && !state.previews.contains_key(key) {
        if *loads > 0 {
            *loads -= 1;
            state.previews.insert(key.to_string(), decode(ui.ctx()));
        } else {
            ui.ctx().request_repaint();
        }
    }
    state.previews.get(key).cloned().flatten()
}

fn library_card(
    ui: &mut egui::Ui,
    state: &mut TextureLibraryState,
    material: &'static Material,
    locale: Locale,
    loads: &mut usize,
) -> Option<Pick> {
    let value = format!("{REFERENCE_PREFIX}{}", material.id);
    let texture = preview(ui, state, &value, loads, |ctx| {
        library_thumbnail::load(ctx, material)
    });
    let name = tr(locale, &material.name);
    let missing = material.color_path().is_none();
    let copied = state.in_project.contains(&material.id.as_str());
    let (badge, status) = if missing {
        (
            Some((icons::WARNING, theme::DANGER)),
            "Missing from this installation",
        )
    } else if copied {
        (Some((icons::CHECK, theme::INFO)), "Copied into the project")
    } else {
        (
            Some((icons::PACKAGE, theme::TEXT_MUTED)),
            "Included with the engine",
        )
    };
    let (response, _) = widgets::asset_card(
        ui,
        widgets::AssetCard {
            name: &truncated_name(name),
            preview: texture.as_ref(),
            placeholder: Some((icons::IMAGE, theme::TEXT_MUTED)),
            badge,
            selected: state.selected.as_deref() == Some(value.as_str()),
        },
    );
    let mut tooltip = format!("{name}\n{} m", material.tile_meters);
    if TERRAIN_LAYERS
        .iter()
        .any(|layer| layer.material == material.id)
    {
        tooltip.push_str(" · ");
        tooltip.push_str(tr(locale, "Terrain"));
    }
    tooltip.push('\n');
    tooltip.push_str(tr(locale, status));
    let rect = response.rect;
    let clicked = response.on_hover_text(tooltip).clicked();
    // Visible on every card, but the engine's own textures stay.
    delete_corner(ui, rect, &value)
        .add_enabled_ui(false, |ui| {
            widgets::icon_action_response(ui, icons::TRASH, CORNER, theme::DANGER)
        })
        .inner
        .on_disabled_hover_text(tr(locale, "Default textures cannot be deleted"));
    (clicked && !missing).then_some(Pick::Select(value))
}

fn user_card(
    ui: &mut egui::Ui,
    state: &mut TextureLibraryState,
    texture: &UserTexture,
    locale: Locale,
    loads: &mut usize,
) -> Option<Pick> {
    let shown = preview(ui, state, &texture.path, loads, |ctx| {
        decode_preview(ctx, &texture.path)
    });
    let missing = !Path::new(&texture.path).is_file();
    let (response, _) = widgets::asset_card(
        ui,
        widgets::AssetCard {
            name: &truncated_name(&texture.name),
            preview: shown.as_ref(),
            placeholder: Some((icons::IMAGE, theme::TEXT)),
            badge: missing.then_some((icons::WARNING, theme::DANGER)),
            selected: state.selected.as_deref() == Some(texture.path.as_str()),
        },
    );
    let rect = response.rect;
    let mut pick = response
        .on_hover_text(&texture.name)
        .clicked()
        .then(|| Pick::Select(texture.path.clone()));

    // Same corner action as the model cards; the confirmation lists its uses.
    let response = delete_corner(ui, rect, &texture.id)
        .add_enabled_ui(true, |ui| {
            widgets::icon_action_response(ui, icons::TRASH, CORNER, theme::DANGER)
        })
        .inner;
    if response.on_hover_text(tr(locale, "Remove asset")).clicked() {
        pick = Some(Pick::Remove(texture.id.clone(), texture.name.clone()));
    }
    pick
}

const CORNER: f32 = 18.0;

/// Child ui over the top right corner of a card.
fn delete_corner(ui: &mut egui::Ui, card: egui::Rect, id: &str) -> egui::Ui {
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(card.max.x - CORNER - 2.0, card.min.y + 2.0),
                egui::vec2(CORNER, CORNER),
            ))
            .layout(egui::Layout::centered_and_justified(
                egui::Direction::TopDown,
            ))
            .id_salt(("texture_card_delete", id)),
    )
}

/// Actions of the selected texture, primary rightmost.
fn footer(ui: &mut egui::Ui, app: &EditorApp, locale: Locale) -> Option<Pick> {
    let selected = app.texture_library.selected.clone();
    let enabled = selected.is_some();
    let value = selected.unwrap_or_default();
    let mut pick = None;
    ui.separator();
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button = |ui: &mut egui::Ui, icon, title, style| {
                widgets::modal_button(ui, icon, tr(locale, title), style, BUTTON_WIDTH, enabled)
            };
            use widgets::ModalButtonStyle::{Primary, Secondary};
            if app.cli.context.is_3d() {
                let used = &app.left_sidebar.box_shape_tool.texture_path;
                let current = enabled && same_texture(used, &value);
                let title = if current {
                    "Stop using it for new figures"
                } else {
                    "Use for new figures"
                };
                if button(ui, icons::SHAPES, title, Primary) {
                    pick = Some(Pick::FigureTexture((!current).then(|| value.clone())));
                }
            } else {
                for (icon, title, action, style) in [
                    (
                        icons::IMAGE_SQUARE,
                        "Use as background",
                        Use2d::Background,
                        Primary,
                    ),
                    (icons::PLUS, "Add to scene", Use2d::Scene, Secondary),
                    (icons::SPARKLE, "Add to sprites", Use2d::Sprite, Secondary),
                ] {
                    if button(ui, icon, title, style) {
                        pick = Some(Pick::Use(action, value.clone()));
                    }
                }
            }
            ui.add_enabled_ui(enabled, |ui| {
                if widgets::small_icon_button_click(
                    ui,
                    icons::COPY,
                    tr(locale, "Copy texture path"),
                ) {
                    ui.ctx().copy_text(value.clone());
                }
            });
        });
    });
    pick
}

/// Whether two references draw the same texture: a figure holds the bake of a
/// user texture, the library its image.
pub(crate) fn same_texture(a: &str, b: &str) -> bool {
    a == b
        || rai_engine_core::texture_refs::user_texture_folder(a)
            .is_some_and(|folder| rai_engine_core::texture_refs::refers_to(b, &folder))
}

/// Name of the sprite made from a selection.
fn resource_name(value: &str, textures: &[UserTexture], locale: Locale) -> String {
    match texture_library::material_for_reference(value) {
        Some(material) => tr(locale, &material.name).to_string(),
        None => textures
            .iter()
            .find(|texture| texture.path == value)
            .map_or_else(|| value.to_string(), |texture| texture.name.clone()),
    }
}

/// Picks an image and loads it into the category, as importing a model does.
fn import_into_category(app: &mut EditorApp, category: &str) {
    let Some(file) = rfd::FileDialog::new()
        .add_filter(
            tr(app.cli.locale, "Image"),
            AssetKind::Background.extensions(),
        )
        .pick_file()
    else {
        return;
    };
    match user_textures::add(app, &file, category) {
        Ok(texture) => app.texture_library.selected = Some(texture.path),
        Err(error) => app.push_log(format!("[Recursos] {error}"), true),
    }
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let is_3d = app.cli.context.is_3d();
    if app.texture_library.context.as_ref() != Some(ui.ctx()) {
        app.texture_library.clear_textures();
        app.texture_library.context = Some(ui.ctx().clone());
    }
    let reopened = app
        .texture_library
        .last_shown
        .is_none_or(|at| at.elapsed() > Duration::from_millis(500));
    app.texture_library.last_shown = Some(Instant::now());
    if reopened {
        app.texture_library.scanned = None;
    }
    app.texture_library.scan(app.extract_dir.as_deref(), is_3d);
    let categories = category_tabs();
    let mut tab = app
        .texture_library
        .tab
        .min(categories.len().saturating_sub(1));
    let textures = user_textures::list(&app.project_state);
    let mut pick = None;

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ui, |ui| {
            let tab_count = categories.len().max(1) as f32;
            let tab_width = ((ui.available_width()
                - ui.spacing().item_spacing.x * (tab_count - 1.0))
                / tab_count)
                .max(60.0);
            ui.horizontal(|ui| {
                for (index, category) in categories.iter().copied().enumerate() {
                    if widgets::modal_tab_icon_sized(
                        ui,
                        icon(category),
                        tr(locale, title(category)),
                        tab == index,
                        tab_width,
                    ) {
                        tab = index;
                        app.texture_library.selected = None;
                    }
                }
            });
            ui.add_space(10.0);

            let category = categories[tab];
            let materials: Vec<&'static Material> = texture_library::materials()
                .iter()
                .filter(|material| material.category == category)
                .collect();
            let own: Vec<&UserTexture> = textures
                .iter()
                .filter(|texture| texture.category == category)
                .collect();
            ui.horizontal(|ui| {
                widgets::modal_title(
                    ui,
                    &format!("{} {}", icon(category), tr(locale, title(category))),
                );
                widgets::tiny(ui, &(materials.len() + own.len()).to_string());
            });
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .id_salt(("texture_library_cards", tab))
                .max_height((ui.available_height() - FOOTER_HEIGHT).max(0.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut loads = LOADS_PER_FRAME;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        if widgets::action_card_stacked(
                            ui,
                            icons::PLUS,
                            tr(locale, "Import in"),
                            tr(locale, "this category"),
                            widgets::ModalButtonStyle::Primary,
                            egui::Vec2::splat(widgets::ASSET_CARD_SIZE),
                            true,
                        ) {
                            pick = Some(Pick::Import);
                        }
                        for texture in &own {
                            let state = &mut app.texture_library;
                            let card = user_card(ui, state, texture, locale, &mut loads);
                            pick = card.or(pick.take());
                        }
                        for material in &materials {
                            let state = &mut app.texture_library;
                            let card = library_card(ui, state, material, locale, &mut loads);
                            pick = card.or(pick.take());
                        }
                    });
                });
            if let Some(action) = footer(ui, app, locale) {
                pick = Some(action);
            }
        });

    app.texture_library.tab = tab;
    match pick {
        Some(Pick::Select(value)) => app.texture_library.selected = Some(value),
        Some(Pick::Remove(id, name)) => {
            if let Some(texture) = user_textures::find(&app.project_state, &id) {
                app.send_engine(json!({
                    "cmd": "purge_user_texture",
                    "folder": texture.folder(),
                    "apply": false,
                }));
            }
            app.left_sidebar.pending_remove_asset = Some(RemoveAssetDraft {
                kind: None,
                id,
                name,
            });
        }
        Some(Pick::Import) => import_into_category(app, categories[tab]),
        Some(Pick::FigureTexture(texture)) => {
            // The figures window takes over once a texture is picked.
            app.texture_library.open = texture.is_none();
            apply_action(app, LeftAction::SetFigureTexture(texture));
        }
        Some(Pick::Use(action, path)) => {
            app.send_engine(match action {
                Use2d::Background => json!({ "cmd": "load_background", "path": path }),
                Use2d::Scene => json!({ "cmd": "load_scenario", "path": path }),
                Use2d::Sprite => {
                    let name = resource_name(&path, &textures, locale);
                    json!({ "cmd": "load_sprite", "path": path, "name": name })
                }
            });
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_library_material_has_a_tab() {
        let categories = category_tabs();
        for material in texture_library::materials() {
            let category: &'static str = &material.category;
            assert!(categories.contains(&category), "{}", material.category);
        }
    }
}
