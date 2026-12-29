use egui::Color32;
use egui_phosphor::regular as icons;
use rai_engine_core::texture_library::TERRAIN_LAYERS;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::theme;
use crate::editor::worldgen;

use super::super::widgets;

/// Terrain layer of each texture slot: the biomes in biome order (grassland,
/// forest, snow, desert) and then the mud.
const BIOME_LAYERS: [&str; 5] = ["Grass", "Forest", "Snow", "Sand", "Mud"];
/// Texture slot of the mud, a surface without a biome.
pub(super) const MUD_SLOT: usize = 4;

/// Snow and mud are surfaces: removing their texture disables nothing.
pub(crate) fn is_surface_slot(slot: usize) -> bool {
    slot == worldgen::SNOW_BIOME || slot == MUD_SLOT
}

fn texture_override(panel: &worldgen::PanelState, slot: usize) -> Option<&String> {
    if slot == MUD_SLOT {
        panel.mud_texture_override.as_ref()
    } else {
        panel.biome_texture_overrides.get(slot)?.as_ref()
    }
}
/// Photos the plugin used to ship; a saved override may still point at one.
const RETIRED_TERRAIN_FILES: [&str; 8] = [
    "Grass.jpg",
    "Dirt.jpg",
    "Clay.jpg",
    "Sand.jpg",
    "Stone.jpg",
    "Snow.jpg",
    "Mud.jpg",
    "Forest_BaseColor.jpg",
];
/// Height of each biome's texture preview; it spans the column width.
pub(super) const BIOME_PREVIEW_HEIGHT: f32 = 96.0;
/// The snow and mud cards are smaller than the biome columns.
const SURFACE_PREVIEW_HEIGHT: f32 = 64.0;
const BIOME_PREVIEW_THUMBNAIL_PX: u32 = 256;
const BIOME_PREVIEW_LARGE_PX: u32 = 1024;

#[derive(Clone)]
enum BiomeTextureSlot {
    Loading(std::sync::Arc<std::sync::Mutex<PendingBiomeTexture>>),
    Uploaded(egui::TextureHandle),
    Failed,
}

#[derive(Clone)]
enum PendingBiomeTexture {
    Loading,
    Ready(egui::ColorImage),
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BiomeTextureSource {
    /// Name of a terrain layer.
    Default(&'static str),
    Custom(std::path::PathBuf),
}

fn biome_texture_source(
    panel: &worldgen::PanelState,
    biome_index: usize,
) -> Option<BiomeTextureSource> {
    let layer = BIOME_LAYERS.get(biome_index).copied();
    match texture_override(panel, biome_index) {
        Some(path) if path.is_empty() => None,
        Some(path) if !is_retired_terrain_photo(std::path::Path::new(path)) => {
            Some(BiomeTextureSource::Custom(std::path::PathBuf::from(path)))
        }
        _ => layer.map(BiomeTextureSource::Default),
    }
}

/// A missing copy of one of the plugin's own photos: the default replaces it.
fn is_retired_terrain_photo(path: &std::path::Path) -> bool {
    !path.is_file()
        && path.parent().is_some_and(|dir| dir.ends_with("terrain"))
        && path
            .file_name()
            .is_some_and(|name| RETIRED_TERRAIN_FILES.iter().any(|file| name == *file))
}

enum BiomeTextureStatus {
    Ready(egui::TextureHandle),
    Loading,
    Missing,
}

fn biome_texture(
    ctx: &egui::Context,
    biome_index: usize,
    source: &BiomeTextureSource,
) -> BiomeTextureStatus {
    let key = match source {
        BiomeTextureSource::Default(layer) => format!("default:{layer}"),
        BiomeTextureSource::Custom(path) => format!("custom:{}", path.display()),
    };
    let id = egui::Id::new(("worldgen_biome_texture", biome_index, key.clone()));
    let slot = ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(id, || start_biome_texture_load(source.clone()))
            .clone()
    });

    match slot {
        BiomeTextureSlot::Uploaded(handle) => BiomeTextureStatus::Ready(handle),
        BiomeTextureSlot::Loading(shared) => {
            let pending = shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            match pending {
                PendingBiomeTexture::Ready(image) => {
                    let handle = ctx.load_texture(
                        format!("worldgen_biome_{biome_index}_{key}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    ctx.data_mut(|data| {
                        data.insert_temp(id, BiomeTextureSlot::Uploaded(handle.clone()));
                    });
                    BiomeTextureStatus::Ready(handle)
                }
                PendingBiomeTexture::Failed => {
                    ctx.data_mut(|data| {
                        data.insert_temp(id, BiomeTextureSlot::Failed);
                    });
                    BiomeTextureStatus::Missing
                }
                PendingBiomeTexture::Loading => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                    BiomeTextureStatus::Loading
                }
            }
        }
        BiomeTextureSlot::Failed => BiomeTextureStatus::Missing,
    }
}

fn start_biome_texture_load(source: BiomeTextureSource) -> BiomeTextureSlot {
    let shared = std::sync::Arc::new(std::sync::Mutex::new(PendingBiomeTexture::Loading));
    let thread_shared = std::sync::Arc::clone(&shared);
    let spawned = std::thread::Builder::new()
        .name("wg-biome-tex".to_owned())
        .spawn(move || {
            let loaded = load_biome_texture_image(&source);
            let mut guard = thread_shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *guard = match loaded {
                Some(image) => PendingBiomeTexture::Ready(image),
                None => PendingBiomeTexture::Failed,
            };
        })
        .is_ok();
    if !spawned && let Ok(mut guard) = shared.lock() {
        *guard = PendingBiomeTexture::Failed;
    }
    BiomeTextureSlot::Loading(shared)
}

fn load_biome_texture_image(source: &BiomeTextureSource) -> Option<egui::ColorImage> {
    load_biome_texture_at(source, BIOME_PREVIEW_THUMBNAIL_PX)
}

fn load_biome_texture_image_large(source: &BiomeTextureSource) -> Option<egui::ColorImage> {
    load_biome_texture_at(source, BIOME_PREVIEW_LARGE_PX)
}

/// The default is the library colour map graded as the terrain shows it.
fn load_biome_texture_at(source: &BiomeTextureSource, side: u32) -> Option<egui::ColorImage> {
    let (path, layer) = match source {
        BiomeTextureSource::Default(name) => {
            let layer = TERRAIN_LAYERS.iter().find(|layer| layer.name == *name)?;
            (layer.library_material()?.color_path()?, Some(layer))
        }
        BiomeTextureSource::Custom(path) => (path.clone(), None),
    };
    let image = rai_engine_core::assets::image_decode::decode_image_file(&path)?;
    let mut rgba = image.thumbnail(side, side).to_rgba8();
    if let Some(layer) = layer {
        layer.grade(&mut rgba);
    }
    let (width, height) = rgba.dimensions();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        rgba.as_raw(),
    ))
}

fn pick_biome_texture_file(locale: crate::editor::cli::Locale) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .add_filter(
            crate::editor::i18n::tr(locale, "Image"),
            &["png", "jpg", "jpeg", "webp"],
        )
        .pick_file()
}

pub(super) fn sync_biome_texture_overrides_to_project(app: &mut EditorApp) {
    app.project_state.worldgen_biome_textures = app.worldgen.panel.biome_texture_overrides.clone();
    app.project_state.worldgen_mud_texture = app
        .worldgen
        .panel
        .mud_texture_override
        .clone()
        .filter(|path| !path.is_empty());
}

/// Gives the engine the own photos of the snow and mud layers.
pub(super) fn send_surface_textures(app: &mut EditorApp) {
    if !app.cli.context.is_3d() {
        return;
    }
    let snow = texture_override(&app.worldgen.panel, worldgen::SNOW_BIOME).cloned();
    let mud = app.worldgen.panel.mud_texture_override.clone();
    app.send_engine(json!({ "cmd": "set_surface_textures", "snow": snow, "mud": mud }));
}

pub(super) fn sync_biome_scatter_to_project(app: &mut EditorApp) {
    app.project_state.worldgen_biome_scatter = Some(
        app.worldgen
            .panel
            .biome_scatter_entries
            .iter()
            .map(|entries| {
                entries
                    .iter()
                    .map(
                        |entry| crate::editor::project_state::WorldgenScatterEntryConfig {
                            model_id: entry.model_id.clone(),
                            customized: entry.customized,
                            max_instances: entry.rules.max_instances,
                            density: entry.rules.density,
                            min_distance: entry.rules.min_distance,
                            altitude_min: entry.rules.altitude_min,
                            altitude_max: entry.rules.altitude_max,
                            max_slope_deg: entry.rules.max_slope_deg,
                            scale_min: entry.rules.scale_min,
                            scale_max: entry.rules.scale_max,
                            random_rotation: entry.rules.random_rotation,
                            cluster_enabled: entry.rules.cluster_enabled,
                            cluster_size: entry.rules.cluster_size,
                            blend_ground: entry.rules.blend_ground,
                            blend_height: entry.rules.blend_height,
                            collision: entry.rules.collision,
                        },
                    )
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_else(|_| std::array::from_fn(|_| Vec::new())),
    );
}

/// Removes one model entry of a biome.
pub(crate) fn remove_scatter_model(app: &mut EditorApp, biome: usize, index: usize) {
    let Some(entries) = app.worldgen.panel.biome_scatter_entries.get_mut(biome) else {
        return;
    };
    if index < entries.len() {
        entries.remove(index);
        sync_biome_scatter_to_project(app);
    }
}

#[derive(Clone)]
pub(super) enum BiomeTextureAction {
    Preview(usize),
    RemoveConfirm(usize),
    RestoreDefault(usize),
    Upload(usize, std::path::PathBuf),
}

pub(super) fn set_biome_texture_override(
    app: &mut EditorApp,
    biome_index: usize,
    value: Option<String>,
) {
    let panel = &mut app.worldgen.panel;
    if biome_index == MUD_SLOT {
        panel.mud_texture_override = value;
    } else if let Some(slot) = panel.biome_texture_overrides.get_mut(biome_index) {
        *slot = value;
    }
    app.worldgen.biome_textures_synced = true;
    sync_biome_texture_overrides_to_project(app);
    if is_surface_slot(biome_index) {
        send_surface_textures(app);
    }
}

pub(super) fn biome_texture_preview(
    ui: &mut egui::Ui,
    panel: &worldgen::PanelState,
    biome_index: usize,
    locale: crate::editor::cli::Locale,
) -> Option<BiomeTextureAction> {
    let source = biome_texture_source(panel, biome_index);
    let height = if is_surface_slot(biome_index) {
        SURFACE_PREVIEW_HEIGHT
    } else {
        BIOME_PREVIEW_HEIGHT
    };
    let size = egui::vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    if let Some(source) = &source {
        match biome_texture(ui.ctx(), biome_index, source) {
            BiomeTextureStatus::Ready(texture) => {
                ui.painter().image(
                    texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            BiomeTextureStatus::Loading => {
                ui.painter().rect_filled(rect, 3.0, theme::ACCORDION_BG);
                let spinner_rect =
                    egui::Rect::from_center_size(rect.center(), egui::vec2(18.0, 18.0));
                let mut overlay = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(spinner_rect)
                        .layout(egui::Layout::top_down(egui::Align::Center)),
                );
                overlay.add(egui::Spinner::new().size(16.0));
            }
            BiomeTextureStatus::Missing => {
                ui.painter().rect_filled(rect, 3.0, theme::ACCORDION_BG);
            }
        }
    } else {
        ui.painter().rect_filled(rect, 3.0, theme::ACCORDION_BG);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "+",
            egui::FontId::proportional(18.0),
            theme::TEXT_MUTED,
        );
    }

    ui.painter().rect_stroke(
        rect,
        3.0,
        egui::Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    let icon_size = egui::vec2(16.0, 16.0);
    let icon_rect = egui::Rect::from_min_size(
        egui::pos2(rect.max.x - icon_size.x - 2.0, rect.min.y + 2.0),
        icon_size,
    );
    let icon_response = ui.interact(
        icon_rect,
        ui.id().with(("biome_tex_action", biome_index)),
        egui::Sense::click(),
    );

    let hovered_preview = response.hovered() && !icon_response.hovered();
    if hovered_preview && source.is_some() {
        ui.painter()
            .rect_filled(rect, 3.0, Color32::from_black_alpha(120));
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::EYE,
            egui::FontId::proportional(20.0),
            Color32::WHITE,
        );
    }

    let mut action = None;

    if source.is_some() {
        let icon_color = if icon_response.hovered() {
            Color32::from_rgb(255, 110, 110)
        } else {
            Color32::from_rgb(220, 70, 70)
        };
        ui.painter().text(
            icon_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::TRASH,
            egui::FontId::proportional(12.0),
            icon_color,
        );
        let _ = icon_response
            .clone()
            .on_hover_text(crate::editor::i18n::tr(locale, "Remove texture"));
        if icon_response.clicked() {
            action = Some(BiomeTextureAction::RemoveConfirm(biome_index));
        } else if response.clicked() {
            action = Some(BiomeTextureAction::Preview(biome_index));
        }
    } else {
        let icon_color = if icon_response.hovered() {
            theme::CONTROL_BLUE
        } else {
            theme::TEXT_MUTED
        };
        ui.painter().text(
            icon_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::ARROW_COUNTER_CLOCKWISE,
            egui::FontId::proportional(13.0),
            icon_color,
        );
        let _ = icon_response
            .clone()
            .on_hover_text(crate::editor::i18n::tr(locale, "Restore default texture"));
        if icon_response.clicked() {
            action = Some(BiomeTextureAction::RestoreDefault(biome_index));
        } else if response.clicked()
            && let Some(path) = pick_biome_texture_file(locale)
        {
            action = Some(BiomeTextureAction::Upload(biome_index, path));
        }
    }

    let hint = if source.is_some() {
        crate::editor::i18n::tr(locale, "Click to preview texture")
    } else {
        crate::editor::i18n::tr(locale, "Click to upload texture")
    };
    let _ = response.on_hover_text(hint);
    action
}

/// Dibuja el cuerpo en la ventana modal externa.
pub(crate) fn biome_texture_name_for_host(
    index: usize,
    locale: crate::editor::cli::Locale,
) -> String {
    biome_texture_name(index, locale)
}

pub(super) fn biome_texture_name(index: usize, locale: crate::editor::cli::Locale) -> String {
    match index {
        0 => crate::editor::i18n::tr(locale, "Grassland").to_owned(),
        1 => crate::editor::i18n::tr(locale, "Forest").to_owned(),
        2 => crate::editor::i18n::tr(locale, "Snow").to_owned(),
        3 => crate::editor::i18n::tr(locale, "Desert").to_owned(),
        MUD_SLOT => crate::editor::i18n::tr(locale, "Mud").to_owned(),
        _ => format!("Biome {}", index + 1),
    }
}

/// Quita la textura asignada: un bioma queda desactivado; la nieve y el lodo
/// siguen en el mundo con la textura de librería.
pub(crate) fn remove_biome_texture(app: &mut EditorApp, index: usize) {
    set_biome_texture_override(app, index, Some(String::new()));
    if is_surface_slot(index) {
        return;
    }
    if let Some(enabled) = app.worldgen.panel.biomes.get_mut(index) {
        *enabled = false;
    }
    app.worldgen.panel.biome_shares = worldgen::normalize_biome_shares(
        &app.worldgen.panel.biome_shares,
        &app.worldgen.panel.biomes,
    );
}

pub(crate) fn show_texture_preview_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(index) = app.worldgen.biome_texture_preview else {
        return;
    };
    let _name = biome_texture_name(index, locale);
    let source = biome_texture_source(&app.worldgen.panel, index);
    egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            let Some(source) = source else {
                ui.centered_and_justified(|ui| {
                    widgets::body_text(ui, crate::editor::i18n::tr(locale, "No texture assigned."));
                });
                return;
            };

            let key = match &source {
                BiomeTextureSource::Default(layer) => format!("default:{layer}"),
                BiomeTextureSource::Custom(path) => format!("custom:{}", path.display()),
            };
            let id = egui::Id::new(("worldgen_biome_texture_large", index, key.clone()));
            let slot = ui.ctx().data_mut(|data| {
                data.get_temp_mut_or_insert_with(id, || {
                    let shared =
                        std::sync::Arc::new(std::sync::Mutex::new(PendingBiomeTexture::Loading));
                    let thread_shared = std::sync::Arc::clone(&shared);
                    let source_clone = source.clone();
                    let _ = std::thread::Builder::new()
                        .name("wg-biome-tex-large".to_owned())
                        .spawn(move || {
                            let loaded = load_biome_texture_image_large(&source_clone);
                            let mut guard = thread_shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            *guard = match loaded {
                                Some(image) => PendingBiomeTexture::Ready(image),
                                None => PendingBiomeTexture::Failed,
                            };
                        });
                    BiomeTextureSlot::Loading(shared)
                })
                .clone()
            });
            let tex = match slot {
                BiomeTextureSlot::Uploaded(h) => Some(h),
                BiomeTextureSlot::Loading(shared) => {
                    let pending = shared
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone();
                    match pending {
                        PendingBiomeTexture::Ready(image) => {
                            let handle = ui.ctx().load_texture(
                                format!("worldgen_biome_large_{index}_{key}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            );
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(id, BiomeTextureSlot::Uploaded(handle.clone()));
                            });
                            Some(handle)
                        }
                        PendingBiomeTexture::Failed => {
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(id, BiomeTextureSlot::Failed);
                            });
                            None
                        }
                        PendingBiomeTexture::Loading => {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(120));
                            None
                        }
                    }
                }
                BiomeTextureSlot::Failed => None,
            };

            if let Some(texture) = tex {
                ui.vertical_centered(|ui| {
                    let [tw, th] = texture.size();
                    let avail = egui::vec2(
                        ui.available_width().max(120.0),
                        ui.available_height().max(120.0),
                    );
                    let tex_size = egui::vec2(tw as f32, th as f32);
                    let scale = (avail.x / tex_size.x.max(1.0)).min(avail.y / tex_size.y.max(1.0));
                    let size = tex_size * scale;
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    ui.painter().image(
                        texture.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                    ui.painter().rect_stroke(
                        rect,
                        3.0,
                        egui::Stroke::new(1.0, theme::BORDER),
                        egui::StrokeKind::Inside,
                    );
                });
            } else {
                let avail = ui.available_size();
                ui.allocate_ui_with_layout(
                    avail,
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        let content_h = 44.0;
                        let top = ((ui.available_height() - content_h) * 0.5).max(0.0);
                        ui.add_space(top);
                        ui.add(egui::Spinner::new().size(28.0));
                        ui.add_space(8.0);
                        widgets::body_text(
                            ui,
                            crate::editor::i18n::tr(locale, "Loading texture..."),
                        );
                    },
                );
            }
        });
}
