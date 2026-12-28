//! Native window of the texture library: the textures shipped with the engine
//! by category and the images the project uses, for 2D and 3D projects. Same
//! layout as the model library window.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use egui_phosphor::regular as icons;
use rai_engine_core::texture_library::{self, Material, REFERENCE_PREFIX, TERRAIN_LAYERS};
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assets::{AssetKind, collect_entity_asset_refs, entities_using_asset};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::theme;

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
const TIER_SUFFIXES: [&str; 4] = ["_t512", "_t1024", "_t2048", "_t4096"];

/// Library categories of the manifest, one tab each, plus the project's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Library(&'static str, &'static str),
    Project,
}

const TABS: [Tab; 7] = [
    Tab::Library("wood", "Wood"),
    Tab::Library("stone", "Stone"),
    Tab::Library("masonry", "Masonry"),
    Tab::Library("metal", "Metal"),
    Tab::Library("ground", "Ground"),
    Tab::Library("organic", "Organic"),
    Tab::Project,
];

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Self::Library(_, title) => title,
            Self::Project => "Project",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Library("wood", _) => icons::TREE,
            Self::Library("stone", _) => icons::MOUNTAINS,
            Self::Library("masonry", _) => icons::WALL,
            Self::Library("metal", _) => icons::WRENCH,
            Self::Library("ground", _) => icons::GLOBE_HEMISPHERE_WEST,
            Self::Library(..) => icons::LEAF,
            Self::Project => icons::FOLDER,
        }
    }
}

/// An image of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProjectImage {
    name: String,
    /// What the engine loads it from.
    path: String,
    /// Library asset that can be removed from here.
    asset: Option<AssetKind>,
}

#[derive(Default)]
pub(crate) struct TextureLibraryState {
    pub(crate) open: bool,
    tab: usize,
    /// `library:<id>` or a project image path.
    selected: Option<String>,
    /// Window the cached previews belong to.
    context: Option<egui::Context>,
    /// By selection value; `None` when the image cannot be decoded.
    previews: HashMap<String, Option<egui::TextureHandle>>,
    scanned: Option<Instant>,
    /// Library ids already copied into the project.
    in_project: Vec<&'static str>,
    /// Project-relative paths of imported figure images.
    imported: Vec<String>,
}

impl TextureLibraryState {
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
        self.imported = match project {
            Some(dir) if is_3d => imported_textures(dir),
            _ => Vec::new(),
        };
    }
}

/// Figure images imported into the project (their tier copies are skipped).
fn imported_textures(project: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(project.join("textures").join("shapes")) else {
        return Vec::new();
    };
    let mut found: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_imported_base(name))
        .map(|name| format!("textures/shapes/{name}"))
        .collect();
    found.sort();
    found
}

fn is_imported_base(file: &str) -> bool {
    file.strip_suffix(".raiasset").is_some_and(|stem| {
        !stem.starts_with("lib_") && !TIER_SUFFIXES.iter().any(|tier| stem.ends_with(tier))
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// In 3D: figure images and biome grounds. In 2D: backgrounds and sprites.
fn project_images(app: &EditorApp) -> Vec<ProjectImage> {
    let active_scene_id = app.scenes.active_scene_id;
    if app.cli.context.is_3d() {
        let biomes = app.project_state.worldgen_biome_textures.iter().flatten();
        return app
            .texture_library
            .imported
            .iter()
            .chain(biomes.filter(|path| !path.is_empty()))
            .map(|path| ProjectImage {
                name: file_name(path).to_string(),
                path: path.clone(),
                asset: None,
            })
            .collect();
    }
    [AssetKind::Background, AssetKind::Sprite]
        .into_iter()
        .flat_map(|kind| {
            app.assets
                .assets(kind)
                .iter()
                .filter(move |asset| asset.is_visible_in_scene(active_scene_id))
                .map(move |asset| ProjectImage {
                    name: asset.name.clone(),
                    path: asset.path.clone(),
                    asset: Some(kind),
                })
        })
        .collect()
}

enum Pick {
    Select(String),
    Remove(AssetKind, String, String),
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

fn decode_preview(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    let image = rai_engine_core::assets::image_decode::decode_image_file(Path::new(path))?
        .thumbnail(96, 96)
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ctx.load_texture(
        format!("project_texture_{path}"),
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
        (None, "Included with the engine")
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
    let clicked = response.on_hover_text(tooltip).clicked();
    (clicked && !missing).then_some(Pick::Select(value))
}

fn project_card(
    ui: &mut egui::Ui,
    state: &mut TextureLibraryState,
    image: &ProjectImage,
    usage: &[(String, String)],
    locale: Locale,
    loads: &mut usize,
) -> Option<Pick> {
    let texture = preview(ui, state, &image.path, loads, |ctx| {
        decode_preview(ctx, &image.path)
    });
    let (response, _) = widgets::asset_card(
        ui,
        widgets::AssetCard {
            name: &truncated_name(&image.name),
            preview: texture.as_ref(),
            placeholder: Some((icons::IMAGE, theme::TEXT)),
            badge: None,
            selected: state.selected.as_deref() == Some(image.path.as_str()),
        },
    );
    let rect = response.rect;
    let mut pick = response
        .on_hover_text(&image.name)
        .clicked()
        .then(|| Pick::Select(image.path.clone()));

    if let Some(kind) = image.asset {
        // Same corner action as the model cards.
        let side = 18.0;
        let mut corner = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(
                    egui::pos2(rect.max.x - side - 2.0, rect.min.y + 2.0),
                    egui::vec2(side, side),
                ))
                .layout(egui::Layout::centered_and_justified(
                    egui::Direction::TopDown,
                ))
                .id_salt(("texture_card_delete", &image.path)),
        );
        let can_delete = usage.is_empty();
        let response = corner
            .add_enabled_ui(can_delete, |ui| {
                widgets::icon_action_response(ui, icons::TRASH, side, theme::DANGER)
            })
            .inner;
        let response = if can_delete {
            response.on_hover_text(tr(locale, "Remove asset"))
        } else {
            response
                .on_disabled_hover_text(super::model_library_modal::in_use_tooltip(locale, usage))
        };
        if response.clicked() {
            pick = Some(Pick::Remove(kind, image.path.clone(), image.name.clone()));
        }
    }
    pick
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
                let current = enabled && app.left_sidebar.box_shape_tool.texture_path == value;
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

/// Name the engine gives the resource made from a selection.
fn resource_name(value: &str, locale: Locale) -> String {
    match texture_library::material_for_reference(value) {
        Some(material) => tr(locale, &material.name).to_string(),
        None => Path::new(value)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(value)
            .to_string(),
    }
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let is_3d = app.cli.context.is_3d();
    if app.texture_library.context.as_ref() != Some(ui.ctx()) {
        app.texture_library.clear_textures();
        app.texture_library.context = Some(ui.ctx().clone());
    }
    app.texture_library.scan(app.extract_dir.as_deref(), is_3d);
    let mut tab = app.texture_library.tab.min(TABS.len() - 1);
    let images = project_images(app);
    let entity_refs = collect_entity_asset_refs(&app.project_state, app.selected_entity.as_ref());
    let mut pick = None;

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
                for (index, entry) in TABS.iter().enumerate() {
                    if widgets::modal_tab_icon_sized(
                        ui,
                        entry.icon(),
                        tr(locale, entry.title()),
                        tab == index,
                        tab_width,
                    ) {
                        tab = index;
                        app.texture_library.selected = None;
                    }
                }
            });
            ui.add_space(10.0);

            let current = TABS[tab];
            let materials: Vec<&'static Material> = texture_library::materials()
                .iter()
                .filter(|material| {
                    matches!(current, Tab::Library(category, _) if material.category == category)
                })
                .collect();
            let count = if current == Tab::Project {
                images.len()
            } else {
                materials.len()
            };
            ui.horizontal(|ui| {
                widgets::modal_title(
                    ui,
                    &format!("{} {}", current.icon(), tr(locale, current.title())),
                );
                widgets::tiny(ui, &count.to_string());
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
                        if current == Tab::Project {
                            let (first, second) = if is_3d {
                                ("Use an image", "from disk")
                            } else {
                                ("Import", "an image")
                            };
                            if widgets::action_card_stacked(
                                ui,
                                icons::PLUS,
                                tr(locale, first),
                                tr(locale, second),
                                widgets::ModalButtonStyle::Primary,
                                egui::Vec2::splat(widgets::ASSET_CARD_SIZE),
                                true,
                            ) {
                                pick = Some(Pick::Import);
                            }
                            for image in &images {
                                let usage = app
                                    .assets
                                    .backgrounds
                                    .iter()
                                    .chain(&app.assets.sprites)
                                    .find(|asset| asset.path == image.path)
                                    .map(|asset| entities_using_asset(&entity_refs, asset))
                                    .unwrap_or_default();
                                let state = &mut app.texture_library;
                                let card =
                                    project_card(ui, state, image, &usage, locale, &mut loads);
                                pick = card.or(pick.take());
                            }
                        }
                        for material in &materials {
                            let state = &mut app.texture_library;
                            let card = library_card(ui, state, material, locale, &mut loads);
                            pick = card.or(pick.take());
                        }
                    });
                    if count == 0 {
                        ui.add_space(6.0);
                        widgets::note(ui, tr(locale, "No textures in this category"));
                    }
                });
            if let Some(action) = footer(ui, app, locale) {
                pick = Some(action);
            }
        });

    app.texture_library.tab = tab;
    match pick {
        Some(Pick::Select(value)) => app.texture_library.selected = Some(value),
        Some(Pick::Remove(kind, path, name)) => {
            app.left_sidebar.pending_remove_asset = Some(RemoveAssetDraft { kind, path, name });
        }
        Some(Pick::Import) if is_3d => {
            let file = rfd::FileDialog::new()
                .add_filter(tr(locale, "Image"), AssetKind::Background.extensions())
                .pick_file();
            if let Some(file) = file {
                let path = file.to_string_lossy().into_owned();
                app.texture_library.open = false;
                apply_action(app, LeftAction::SetFigureTexture(Some(path)));
            }
        }
        Some(Pick::Import) => {
            apply_action(app, LeftAction::ImportAsset(AssetKind::Background));
        }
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
                    let name = resource_name(&path, locale);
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
    fn only_imported_base_files_are_listed() {
        assert!(is_imported_base("skin.raiasset"));
        assert!(!is_imported_base("skin_t512.raiasset"));
        assert!(!is_imported_base("lib_brick_pbr.raiasset"));
        assert!(!is_imported_base("notes.txt"));
    }

    #[test]
    fn every_library_material_has_a_tab() {
        for material in texture_library::materials() {
            assert!(
                TABS.iter()
                    .any(|tab| matches!(tab, Tab::Library(key, _) if *key == material.category)),
                "{}",
                material.category
            );
        }
    }
}
