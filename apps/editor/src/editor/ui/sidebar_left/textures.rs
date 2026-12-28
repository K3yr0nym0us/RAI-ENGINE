//! Textures of the project and of the library shipped with the engine.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use rai_engine_core::texture_library::{self, Material, REFERENCE_PREFIX, TERRAIN_LAYERS};

use super::*;
use crate::editor::ui::library_thumbnail;

/// Thumbnails decoded per frame, so scrolling does not stall.
const LOADS_PER_FRAME: usize = 2;
/// How often the files behind the rows are looked at again.
const SCAN_EVERY: Duration = Duration::from_secs(2);
/// Width taken by the two row actions.
const ROW_ACTIONS: f32 = 56.0;
const TIER_SUFFIXES: [&str; 4] = ["_t512", "_t1024", "_t2048", "_t4096"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Availability {
    Missing,
    Included,
    InProject,
}

#[derive(Default)]
pub(super) struct TextureListCache {
    /// `None` when the preview cannot be decoded.
    thumbnails: HashMap<&'static str, Option<egui::TextureHandle>>,
    scanned: Option<Instant>,
    library: HashMap<&'static str, Availability>,
    /// Project-relative paths of imported figure images.
    imported: Vec<String>,
}

impl TextureListCache {
    fn scan(&mut self, project: Option<&Path>) {
        if self.scanned.is_some_and(|at| at.elapsed() < SCAN_EVERY) {
            return;
        }
        self.scanned = Some(Instant::now());
        self.library = texture_library::materials()
            .iter()
            .map(|material| {
                let state =
                    if project.is_some_and(|dir| dir.join(material.project_path()).is_file()) {
                        Availability::InProject
                    } else if material.color_path().is_some() {
                        Availability::Included
                    } else {
                        Availability::Missing
                    };
                (material.id.as_str(), state)
            })
            .collect();
        self.imported = project.map(imported_textures).unwrap_or_default();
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

pub(super) fn is_imported_base(file: &str) -> bool {
    file.strip_suffix(".raiasset").is_some_and(|stem| {
        !stem.starts_with("lib_") && !TIER_SUFFIXES.iter().any(|tier| stem.ends_with(tier))
    })
}

fn category_name(category: &str, locale: Locale) -> String {
    let source = match category {
        "wood" => "Wood",
        "stone" => "Stone",
        "masonry" => "Masonry",
        "metal" => "Metal",
        "ground" => "Ground",
        "organic" => "Organic",
        other => return other.to_string(),
    };
    crate::editor::i18n::tr(locale, source).to_string()
}

pub(super) struct ProjectTextures<'a> {
    pub dir: Option<&'a Path>,
    /// Ground images the user assigned to generated biomes.
    pub biome_images: &'a [Option<String>],
    /// Texture new figures are created with.
    pub figure_texture: &'a str,
}

pub(super) fn textures_body(
    ui: &mut egui::Ui,
    cache: &mut TextureListCache,
    project: ProjectTextures<'_>,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    cache.scan(project.dir);

    let biomes: Vec<&str> = project
        .biome_images
        .iter()
        .flatten()
        .map(String::as_str)
        .filter(|path| !path.is_empty())
        .collect();
    if !cache.imported.is_empty() || !biomes.is_empty() {
        widgets::caption(ui, crate::editor::i18n::tr(locale, "Project textures"));
        ui.add_space(4.0);
        for path in &cache.imported {
            widgets::list_row(ui, file_name(path), ROW_ACTIONS, |ui| {
                row_actions(ui, path, project.figure_texture, true, locale, actions);
            });
        }
        for path in biomes {
            widgets::list_row(ui, file_name(path), ROW_ACTIONS, |ui| {
                copy_action(ui, path, locale);
            });
            widgets::tiny(
                ui,
                crate::editor::i18n::tr(locale, "Ground of a generated biome"),
            );
        }
        ui.add_space(8.0);
    }

    widgets::caption(ui, crate::editor::i18n::tr(locale, "Engine library"));
    ui.add_space(4.0);
    let mut loads = LOADS_PER_FRAME;
    for material in texture_library::materials() {
        library_row(ui, cache, material, &project, locale, &mut loads, actions);
        ui.add_space(4.0);
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn library_row(
    ui: &mut egui::Ui,
    cache: &mut TextureListCache,
    material: &'static Material,
    project: &ProjectTextures<'_>,
    locale: Locale,
    loads: &mut usize,
    actions: &mut Vec<LeftAction>,
) {
    let id = material.id.as_str();
    let name = crate::editor::i18n::tr(locale, &material.name);
    let availability = cache
        .library
        .get(id)
        .copied()
        .unwrap_or(Availability::Missing);
    let reference = format!("{REFERENCE_PREFIX}{id}");
    let selected = project.figure_texture == reference;

    ui.horizontal(|ui| {
        // Only rows on screen decode their preview.
        let tile = egui::Rect::from_min_size(
            ui.cursor().min,
            egui::Vec2::splat(widgets::TEXTURE_TILE_SIZE),
        );
        if ui.is_rect_visible(tile) && !cache.thumbnails.contains_key(id) {
            if *loads > 0 {
                *loads -= 1;
                cache
                    .thumbnails
                    .insert(id, library_thumbnail::load(ui.ctx(), material));
            } else {
                ui.ctx().request_repaint();
            }
        }
        let texture = cache.thumbnails.get(id).and_then(Option::as_ref);
        let usable = availability != Availability::Missing;
        if widgets::texture_tile(ui, texture, selected, name) && usable {
            actions.push(LeftAction::SetFigureTexture(
                (!selected).then(|| reference.clone()),
            ));
        }
        ui.vertical(|ui| {
            widgets::body_text(ui, name);
            let mut detail = format!(
                "{} · {} m",
                category_name(&material.category, locale),
                material.tile_meters
            );
            if TERRAIN_LAYERS.iter().any(|layer| layer.material == id) {
                detail.push_str(" · ");
                detail.push_str(crate::editor::i18n::tr(locale, "Terrain"));
            }
            widgets::tiny(ui, &detail);
            widgets::tiny(
                ui,
                crate::editor::i18n::tr(
                    locale,
                    match availability {
                        Availability::Missing => "Missing from this installation",
                        Availability::Included => "Included with the engine",
                        Availability::InProject => "Copied into the project",
                    },
                ),
            );
            ui.horizontal(|ui| {
                row_actions(
                    ui,
                    &reference,
                    project.figure_texture,
                    usable,
                    locale,
                    actions,
                );
            });
        });
    });
}

fn copy_action(ui: &mut egui::Ui, value: &str, locale: Locale) {
    if widgets::icon_action(
        ui,
        icons::COPY,
        18.0,
        crate::editor::theme::INFO,
        crate::editor::i18n::tr(locale, "Copy texture path"),
    ) {
        ui.ctx().copy_text(value.to_string());
    }
}

/// Use it for new figures (or stop using it) and copy its path.
fn row_actions(
    ui: &mut egui::Ui,
    value: &str,
    current: &str,
    usable: bool,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    copy_action(ui, value, locale);
    let selected = current == value;
    let (icon, color, hint) = if selected {
        (
            icons::X,
            crate::editor::theme::DANGER,
            "Stop using it for new figures",
        )
    } else {
        (
            icons::SHAPES,
            crate::editor::theme::ACCENT,
            "Use for new figures",
        )
    };
    ui.add_enabled_ui(usable, |ui| {
        if widgets::icon_action(ui, icon, 18.0, color, crate::editor::i18n::tr(locale, hint)) {
            actions.push(LeftAction::SetFigureTexture(
                (!selected).then(|| value.to_string()),
            ));
        }
    });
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
    fn every_library_category_is_translated() {
        for material in texture_library::materials() {
            assert_ne!(
                category_name(&material.category, Locale::default()),
                material.category
            );
        }
    }
}
