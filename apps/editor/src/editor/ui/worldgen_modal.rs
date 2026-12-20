//! Contenido de la ventana nativa del generador de mundo.
//!
//! Configuración de terreno (tamaño, elementos y biomas), distribución de
//! blueprints por modelo y acciones de generación. Los comandos `world_gen_*`
//! los envía el propio editor.

use egui::{Color32, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::worldgen;

use super::{accordion, widgets};

const DANGER_BG: Color32 = Color32::from_rgb(0x84, 0x1c, 0x24);
const DANGER_TEXT: Color32 = Color32::from_rgb(0xff, 0xd8, 0xda);
/// `h-100`: los dos fieldsets de la fila comparten la altura del más alto.
const FIELDSET_PAIR_MIN_HEIGHT: f32 = 244.0;
/// Los dos paneles de la fila (terreno / blueprints) comparten altura.
const SIDE_PANEL_MIN_HEIGHT: f32 = 520.0;

// Colores Bootstrap del `WorldGenModalBody` original (root font 14 px).
const BTN_PRIMARY: Color32 = Color32::from_rgb(0x0d, 0x6e, 0xfd);
const BTN_PRIMARY_HOVER: Color32 = Color32::from_rgb(0x0b, 0x5e, 0xd7);
const BTN_SECONDARY: Color32 = Color32::from_rgb(0x6c, 0x75, 0x7d);
const BTN_DANGER: Color32 = Color32::from_rgb(0xdc, 0x35, 0x45);

#[derive(Clone, Copy)]
enum Btn {
    /// `.btn-primary` — Generar mundo.
    Primary,
    /// `.btn-outline-secondary` — Detener.
    OutlineSecondary,
    /// `.btn-outline-danger` - Limpiar.
    OutlineDanger,
}

/// Spinner circular tipo Bootstrap (`spinner-border-sm`), animado con el
/// tiempo de la app. Se usa en lugar del icono de play mientras se genera.
fn draw_spinner(ui: &egui::Ui, center: egui::Pos2, radius: f32, color: Color32) {
    // Sin repeticiones el spinner se quedaría quieto: pedimos repintado.
    ui.ctx().request_repaint();
    let time = ui.ctx().input(|input| input.time) as f32;
    let angle = time * 5.0;
    let painter = ui.painter();
    painter.circle(
        center,
        radius,
        Color32::TRANSPARENT,
        egui::Stroke::new(2.0, color.linear_multiply(0.3)),
    );
    let sweep = std::f32::consts::FRAC_PI_2 * 1.4;
    let steps = 14;
    let points: Vec<egui::Pos2> = (0..=steps)
        .map(|index| {
            let a = angle + sweep * (index as f32 / steps as f32);
            center + egui::vec2(a.cos() * radius, a.sin() * radius)
        })
        .collect();
    painter.line(points, egui::Stroke::new(2.0, color));
}

/// Botones del modal original. Se pintan aquí para no cambiar el estilo
/// `Primary` verde que `widgets::modal_button` usa en las demás modales egui.
fn bootstrap_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    kind: Btn,
    width: f32,
    enabled: bool,
    spinner: bool,
) -> bool {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.5 };

    let (fill, hover_fill, stroke, text) = match kind {
        Btn::Primary => (BTN_PRIMARY, BTN_PRIMARY_HOVER, BTN_PRIMARY, Color32::WHITE),
        Btn::OutlineSecondary => (
            Color32::TRANSPARENT,
            BTN_SECONDARY,
            BTN_SECONDARY,
            BTN_SECONDARY,
        ),
        Btn::OutlineDanger => (Color32::TRANSPARENT, BTN_DANGER, BTN_DANGER, BTN_DANGER),
    };
    // Bootstrap: los outline se rellenan y pasan a texto blanco en hover.
    let (fill, text) = if hovered {
        (hover_fill, Color32::WHITE)
    } else {
        (fill, text)
    };

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(4),
        fill.linear_multiply(alpha),
        egui::Stroke::new(1.0, stroke.linear_multiply(alpha)),
        egui::StrokeKind::Inside,
    );
    let font = egui::FontId::proportional(13.0);
    let text_color = text.linear_multiply(alpha);
    if spinner {
        // Igual que el React: `spinner-border spinner-border-sm me-1` antes
        // del texto mientras se escanean columnas / se generan chunks.
        let radius = 6.5;
        let gap = 6.0;
        let text_width = painter
            .layout_no_wrap(label.to_owned(), font.clone(), text_color)
            .size()
            .x;
        let start_x = rect.center().x - (radius * 2.0 + gap + text_width) * 0.5;
        draw_spinner(
            ui,
            egui::pos2(start_x + radius, rect.center().y),
            radius,
            text_color,
        );
        painter.text(
            egui::pos2(
                start_x + radius * 2.0 + gap + text_width * 0.5,
                rect.center().y,
            ),
            egui::Align2::CENTER_CENTER,
            label,
            font,
            text_color,
        );
    } else {
        let content = if icon.is_empty() {
            label.to_owned()
        } else {
            format!("{icon}  {label}")
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            content,
            font,
            text_color,
        );
    }

    enabled && response.clicked()
}

/// Barra de progreso con porcentaje y contador para las dos fases de la
/// generación: escaneo de columnas y creación de chunks. El motor emite
/// `world_gen_progress` en ambas, así que siempre hay algo que mostrar.
fn generation_progress(
    ui: &mut egui::Ui,
    locale: crate::editor::cli::Locale,
    generation: worldgen::Generation,
) {
    let (label, done, total) = match generation.phase {
        worldgen::GenerationPhase::Scan => (
            t(locale, "Scanning columns…"),
            generation.completed,
            generation.total,
        ),
        worldgen::GenerationPhase::Mesh => (
            t(locale, "Generating world…"),
            generation.completed,
            generation.total,
        ),
    };
    let ratio = if total > 0 {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let detail = if total > 0 {
        format!(
            "{label} · {done}/{total} ({}%)",
            (ratio * 100.0).round() as u32
        )
    } else {
        label
    };
    ui.label(RichText::new(detail).size(11.0).color(theme::TEXT_MUTED));
    ui.add_space(3.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(4), theme::BORDER);
    if ratio > 0.0 {
        let mut filled = rect;
        filled.max.x = rect.min.x + rect.width() * ratio;
        painter.rect_filled(filled, egui::CornerRadius::same(4), theme::CONTROL_BLUE);
    }
}

fn t(locale: crate::editor::cli::Locale, en: &'static str) -> String {
    tr(locale, en).to_string()
}

fn localize_toast(locale: crate::editor::cli::Locale, message: &str) -> String {
    match message {
        "World ready" => t(locale, "World ready"),
        "World generation failed" => t(locale, "World generation failed"),
        other => other.to_string(),
    }
}

/// Marco con borde y leyenda equivalente a `<fieldset><legend>`.
fn fieldset(
    ui: &mut egui::Ui,
    legend: &str,
    centered: bool,
    min_height: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(6)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            // React: `<fieldset class="col-6 h-100">` es block-level: ocupa
            // todo el ancho que le toca. egui encoge el Frame a su contenido
            // salvo que se fuerce el ancho del ui interior.
            ui.set_width(ui.available_width());
            if min_height > 0.0 {
                ui.set_min_height(min_height);
            }
            // React: `<legend class="fs-5 fw-semibold text-uppercase">`; con
            // root de 14 px, `fs-5` son 17.5 px. Centrado con el ancho real
            // del texto en vez del offset fijo que usaba la migra inicial.
            let title = legend.to_uppercase();
            if centered {
                // `add_space` en un layout top_down suma espacio VERTICAL:
                // tiene que ir dentro de una fila horizontal para centrar.
                widgets::top_row(ui, |ui| {
                    let width = ui
                        .painter()
                        .layout_no_wrap(
                            title.clone(),
                            egui::FontId::proportional(17.5),
                            theme::TEXT,
                        )
                        .size()
                        .x;
                    let space = ((ui.available_width() - width) * 0.5).max(0.0);
                    ui.add_space(space);
                    ui.label(
                        RichText::new(title.clone())
                            .size(17.5)
                            .strong()
                            .color(theme::TEXT),
                    );
                });
            } else {
                ui.label(RichText::new(title).size(17.5).strong().color(theme::TEXT));
            }
            ui.add_space(2.0);
            add_contents(ui);
        });
}

/// Altura fija para todos los labels: así un texto de dos líneas no desplaza
/// su input respecto a los de la misma fila.
const FIELD_LABEL_HEIGHT: f32 = 30.0;

/// Campo numérico entero con icono Phosphor delante del label.
fn uint_field_with_icon(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    value: &mut u32,
    min: u32,
    max: u32,
) {
    ui.vertical(|ui| {
        ui.add_space(6.0);
        let width = ui.available_width();
        let text = if icon.is_empty() {
            label.to_owned()
        } else {
            format!("{icon}  {label}")
        };
        ui.add_sized(
            egui::vec2(width, FIELD_LABEL_HEIGHT),
            egui::Label::new(RichText::new(text).size(12.0).color(theme::TEXT_MUTED)).wrap(),
        );
        ui.add_sized(
            egui::vec2(width, 24.0),
            egui::DragValue::new(value)
                .range(min..=max)
                .speed(1.0)
                .custom_formatter(|value, _| format!("{:.0}", value)),
        );
    });
}

fn slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    suffix: &str,
) {
    ui.add_space(10.0);
    ui.label(
        RichText::new(format!("{label}: {value:.2}{suffix}"))
            .size(12.0)
            .color(theme::TEXT_MUTED),
    );
    // Mismo range que el resto del editor; ocupa todo el ancho disponible.
    widgets::range_slider(ui, value, min, max, step, theme::CONTROL_BLUE);
}

const BIOME_TEXTURE_FILES: [&str; 5] = [
    "Grass.jpg",
    "Forest_BaseColor.jpg",
    "Snow.jpg",
    "Sand.jpg",
    "Stone.jpg",
];
const BIOME_PREVIEW_SIZE: f32 = 52.0;
const BIOME_PREVIEW_THUMBNAIL_PX: u32 = 64;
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
    Default(String),
    Custom(std::path::PathBuf),
}

fn biome_texture_source(
    panel: &worldgen::PanelState,
    biome_index: usize,
) -> Option<BiomeTextureSource> {
    match panel.biome_texture_overrides.get(biome_index) {
        Some(Some(path)) if path.is_empty() => None,
        Some(Some(path)) => Some(BiomeTextureSource::Custom(std::path::PathBuf::from(path))),
        _ => BIOME_TEXTURE_FILES
            .get(biome_index)
            .map(|file| BiomeTextureSource::Default((*file).to_owned())),
    }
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
        BiomeTextureSource::Default(file) => format!("default:{file}"),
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
    let bytes = match source {
        BiomeTextureSource::Default(file) => {
            let path = resolve_biome_texture_path(file)?;
            std::fs::read(path).ok()?
        }
        BiomeTextureSource::Custom(path) => std::fs::read(path).ok()?,
    };
    let image = image::load_from_memory(&bytes).ok()?;
    let thumb = image.thumbnail(BIOME_PREVIEW_THUMBNAIL_PX, BIOME_PREVIEW_THUMBNAIL_PX);
    let rgba = thumb.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        rgba.as_raw(),
    ))
}

fn load_biome_texture_image_large(source: &BiomeTextureSource) -> Option<egui::ColorImage> {
    let bytes = match source {
        BiomeTextureSource::Default(file) => {
            let path = resolve_biome_texture_path(file)?;
            std::fs::read(path).ok()?
        }
        BiomeTextureSource::Custom(path) => std::fs::read(path).ok()?,
    };
    let image = image::load_from_memory(&bytes).ok()?;
    let thumb = image.thumbnail(BIOME_PREVIEW_LARGE_PX, BIOME_PREVIEW_LARGE_PX);
    let rgba = thumb.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        rgba.as_raw(),
    ))
}

fn resolve_biome_texture_path(file: &str) -> Option<std::path::PathBuf> {
    let rel = std::path::Path::new("plugins/worldgen/assets/terrain").join(file);
    let candidates = [
        std::env::current_dir().ok().map(|dir| dir.join(&rel)),
        Some(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../")
                .join(&rel),
        ),
        Some(
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
                .unwrap_or_else(|| std::path::PathBuf::from("."))
                .join(&rel),
        ),
    ];
    candidates.into_iter().flatten().find(|path| path.is_file())
}

fn pick_biome_texture_file() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
}

fn sync_biome_texture_overrides_to_project(app: &mut EditorApp) {
    app.project_state.worldgen_biome_textures = app.worldgen.panel.biome_texture_overrides.clone();
}

fn sync_biome_scatter_to_project(app: &mut EditorApp) {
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
                        },
                    )
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_else(|_| std::array::from_fn(|_| Vec::new())),
    );
}

#[derive(Clone)]
enum BiomeTextureAction {
    Preview(usize),
    RemoveConfirm(usize),
    RestoreDefault(usize),
    Upload(usize, std::path::PathBuf),
}

fn set_biome_texture_override(app: &mut EditorApp, biome_index: usize, value: Option<String>) {
    if let Some(slot) = app
        .worldgen
        .panel
        .biome_texture_overrides
        .get_mut(biome_index)
    {
        *slot = value;
    }
    app.worldgen.biome_textures_synced = true;
    sync_biome_texture_overrides_to_project(app);
}

fn biome_texture_preview(
    ui: &mut egui::Ui,
    panel: &worldgen::PanelState,
    biome_index: usize,
    locale: crate::editor::cli::Locale,
) -> Option<BiomeTextureAction> {
    let source = biome_texture_source(panel, biome_index);
    let size = egui::vec2(BIOME_PREVIEW_SIZE, BIOME_PREVIEW_SIZE);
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
            && let Some(path) = pick_biome_texture_file()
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

fn terrain_configuration(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let mut texture_actions: Vec<BiomeTextureAction> = Vec::new();
    {
        let panel = &mut app.worldgen.panel;
        let caps = worldgen::feature_caps(worldgen::size_to_radius(panel.size));

        fieldset(
            ui,
            &t(locale, "Terrain configuration"),
            true,
            SIDE_PANEL_MIN_HEIGHT,
            |ui| {
                widgets::top_row(ui, |ui| {
                    // `col-6` cada uno: 50 % del ancho del panel, con el gap
                    // descontado para que no quede hueco a la derecha.
                    let gap = ui.spacing().item_spacing.x;
                    let half = (ui.available_width() - gap) / 2.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(half, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            fieldset(
                                ui,
                                &t(locale, "Size settings"),
                                false,
                                FIELDSET_PAIR_MIN_HEIGHT,
                                |ui| {
                                    ui.label(
                                        RichText::new(t(locale, "Seed"))
                                            .size(11.0)
                                            .color(theme::TEXT_MUTED),
                                    );
                                    widgets::top_row(ui, |ui| {
                                        ui.add_sized(
                                            egui::vec2(112.0, 24.0),
                                            egui::DragValue::new(&mut panel.seed)
                                                .range(0..=u32::MAX)
                                                .speed(1.0),
                                        );
                                        if ui
                                            .button(icons::ARROWS_CLOCKWISE)
                                            .on_hover_text(t(locale, "New random seed"))
                                            .clicked()
                                        {
                                            let mut bytes = [0u8; 4];
                                            if getrandom::fill(&mut bytes).is_ok() {
                                                panel.seed = u32::from_le_bytes(bytes);
                                            }
                                        }
                                    });
                                    let mut size = panel.size as f32;
                                    slider(
                                        ui,
                                        &t(locale, "World size (m)"),
                                        &mut size,
                                        worldgen::SIZE_MIN as f32,
                                        worldgen::SIZE_MAX as f32,
                                        8.0,
                                        " m",
                                    );
                                    let new_size = size.round() as u32;
                                    if new_size != panel.size {
                                        let current = std::mem::take(panel);
                                        *panel = current.clamp_to_size(new_size);
                                    }
                                    let mut voxel = panel.voxel_size;
                                    slider(
                                        ui,
                                        &t(locale, "Voxel size (m)"),
                                        &mut voxel,
                                        0.25,
                                        4.0,
                                        0.25,
                                        " m",
                                    );
                                    panel.voxel_size = voxel;
                                },
                            );
                        },
                    );
                    ui.add_space(gap);
                    ui.allocate_ui_with_layout(
                        egui::vec2(half, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            fieldset(
                                ui,
                                &t(locale, "Terrain elements"),
                                false,
                                FIELDSET_PAIR_MIN_HEIGHT,
                                |ui| {
                                    let fields: [(&str, &str, &mut u32, u32); 9] = [
                                        (
                                            icons::MOUNTAINS,
                                            &t(locale, "Mountains"),
                                            &mut panel.mountains,
                                            caps.mountains,
                                        ),
                                        (
                                            icons::TREE_EVERGREEN,
                                            &t(locale, "Hills"),
                                            &mut panel.hills,
                                            caps.hills,
                                        ),
                                        (
                                            icons::CHART_LINE_DOWN,
                                            &t(locale, "Valleys"),
                                            &mut panel.valleys,
                                            caps.valleys,
                                        ),
                                        (
                                            icons::SUN_HORIZON,
                                            &t(locale, "Plains"),
                                            &mut panel.plains,
                                            caps.plains,
                                        ),
                                        (
                                            icons::BARRICADE,
                                            &t(locale, "Cliffs"),
                                            &mut panel.cliffs,
                                            caps.cliffs,
                                        ),
                                        (
                                            icons::DROP_SIMPLE,
                                            &t(locale, "Lakes"),
                                            &mut panel.lakes,
                                            caps.lakes,
                                        ),
                                        (
                                            icons::WAVES,
                                            &t(locale, "Rivers"),
                                            &mut panel.rivers,
                                            caps.rivers,
                                        ),
                                        (
                                            icons::FALLOUT_SHELTER,
                                            &t(locale, "Caves"),
                                            &mut panel.caves,
                                            caps.caves,
                                        ),
                                        (
                                            icons::CLOUD_RAIN,
                                            &t(locale, "Waterfalls"),
                                            &mut panel.waterfalls,
                                            caps.waterfalls,
                                        ),
                                    ];
                                    let mut iter = fields.into_iter();
                                    for _row in 0..3 {
                                        widgets::top_row(ui, |ui| {
                                            // Calcular la columna una sola vez y
                                            // descontar el espaciado entre columnas:
                                            // si no, 3 columnas ocupan más que el
                                            // ancho disponible y se corta el lado.
                                            let gap = ui.spacing().item_spacing.x;
                                            let col = (ui.available_width() - gap * 2.0) / 3.0;
                                            for _col in 0..3 {
                                                if let Some((icon, label, value, max)) = iter.next()
                                                {
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(col, 0.0),
                                                        egui::Layout::top_down(egui::Align::Min),
                                                        |ui| {
                                                            uint_field_with_icon(
                                                                ui, icon, label, value, 0, max,
                                                            )
                                                        },
                                                    );
                                                }
                                            }
                                        });
                                    }
                                },
                            );
                        },
                    );
                });

                let radius = worldgen::size_to_radius(panel.size);
                let biome_slots = worldgen::max_biome_slots(radius);
                ui.add_space(10.0);
                ui.label(
                    RichText::new(t(locale, "Biomes"))
                        .size(17.5)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new(
                        t(locale, "This size fits up to {n} biomes")
                            .replace("{n}", &biome_slots.to_string()),
                    )
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
                );
                ui.add_space(6.0);
                let enabled_count = panel.biomes.iter().filter(|enabled| **enabled).count();
                let names = [
                    t(locale, "Grassland"),
                    t(locale, "Forest"),
                    t(locale, "Snow"),
                    t(locale, "Desert"),
                    t(locale, "Volcanic"),
                ];
                let mut biomes = panel.biomes;
                let mut shares = panel.biome_shares;
                widgets::top_row(ui, |ui| {
                    let gap = ui.spacing().item_spacing.x;
                    let column = (ui.available_width() - gap * 4.0) / 5.0;
                    for index in 0..5 {
                        ui.allocate_ui_with_layout(
                            egui::vec2(column, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                let texture_missing = matches!(
                                    panel.biome_texture_overrides.get(index),
                                    Some(Some(path)) if path.is_empty()
                                );
                                if texture_missing && biomes[index] {
                                    biomes[index] = false;
                                    shares = worldgen::normalize_biome_shares(&shares, &biomes);
                                } else if texture_missing {
                                    biomes[index] = false;
                                }
                                let at_cap = !biomes[index] && enabled_count >= biome_slots;
                                // Solo los controles deshabilitados llevan tooltip,
                                // explicando el motivo.
                                let switch_hint = if texture_missing {
                                    crate::editor::i18n::tr(
                                        locale,
                                        "Assign or restore a texture to enable this biome",
                                    )
                                    .to_owned()
                                } else if at_cap {
                                    t(locale, "Biome limit reached for this world size")
                                } else {
                                    String::new()
                                };
                                let share_locked = !biomes[index] || enabled_count <= 1;
                                let slider_hint = if share_locked {
                                    if !biomes[index] {
                                        t(locale, "Enable the biome to adjust its share")
                                    } else {
                                        t(locale, "With only one biome enabled the share is fixed")
                                    }
                                } else {
                                    String::new()
                                };

                                ui.horizontal(|ui| {
                                    if let Some(action) =
                                        biome_texture_preview(ui, panel, index, locale)
                                    {
                                        texture_actions.push(action);
                                    }
                                    let controls_width = ui.available_width();
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(controls_width, BIOME_PREVIEW_SIZE),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.add_enabled_ui(!at_cap && !texture_missing, |ui| {
                                                // Switch + nombre del bioma a la derecha del cuadro.
                                                widgets::top_row(ui, |ui| {
                                                    if widgets::switch_value(
                                                        ui,
                                                        &mut biomes[index],
                                                        &switch_hint,
                                                    ) {
                                                        let _ = worldgen::biome_share_range(
                                                            biomes
                                                                .iter()
                                                                .filter(|enabled| **enabled)
                                                                .count(),
                                                        );
                                                        shares = worldgen::toggle_biome_share(
                                                            &shares, &biomes, index,
                                                        );
                                                    }
                                                    ui.label(
                                                        RichText::new(&names[index])
                                                            .size(14.0)
                                                            .color(theme::TEXT),
                                                    );
                                                });
                                            });

                                            // Slider debajo del switch, al lado derecho del cuadro.
                                            let share_row = widgets::top_row(ui, |ui| {
                                                let slider_width =
                                                    (ui.available_width() - 34.0).max(20.0);
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(slider_width, 0.0),
                                                    egui::Layout::top_down(egui::Align::Min),
                                                    |ui| {
                                                        ui.add_enabled_ui(!share_locked, |ui| {
                                                            let mut share = shares[index] as f32;
                                                            if widgets::range_slider_no_tooltip(
                                                                ui,
                                                                &mut share,
                                                                0.0,
                                                                100.0,
                                                                1.0,
                                                                theme::CONTROL_BLUE,
                                                            ) && share.round() as u32
                                                                != shares[index]
                                                            {
                                                                shares =
                                                                worldgen::rebalance_biome_shares(
                                                                    &shares,
                                                                    &biomes,
                                                                    index,
                                                                    share.round() as u32,
                                                                );
                                                            }
                                                        });
                                                    },
                                                );
                                                ui.label(
                                                    RichText::new(format!("{}%", shares[index]))
                                                        .size(11.0)
                                                        .color(theme::TEXT_MUTED),
                                                );
                                            });
                                            if !slider_hint.is_empty() {
                                                let _ =
                                                    share_row.response.on_hover_text(slider_hint);
                                            }
                                        },
                                    );
                                });
                            },
                        );
                    }
                });
                panel.biomes = biomes;
                panel.biome_shares = shares;
                panel.biome_scatter_entries = worldgen::normalize_biome_scatter_entries(
                    &panel.biome_scatter_entries,
                    &panel.biomes,
                );
                ui.label(
                    RichText::new(
                        t(
                            locale,
                            "Enabled biomes always add up to 100% of the world, at least {n}% each",
                        )
                        .replace("{n}", &worldgen::MIN_BIOME_SHARE.to_string()),
                    )
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
                );

                // React: `<div class="form-check mt-2">` dentro del bloque de
                // biomas, separado por una línea horizontal.
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                widgets::top_row(ui, |ui| {
                    widgets::switch_value(ui, &mut panel.replace_world, "");
                    ui.label(
                        RichText::new(t(locale, "Replace current world"))
                            .size(12.0)
                            .color(theme::TEXT),
                    );
                });
            },
        );
    }
    for action in texture_actions {
        match action {
            BiomeTextureAction::Preview(index) => app.worldgen.biome_texture_preview = Some(index),
            BiomeTextureAction::RemoveConfirm(index) => {
                app.worldgen.biome_texture_remove_confirm = Some(index);
            }
            BiomeTextureAction::RestoreDefault(index) => {
                set_biome_texture_override(app, index, None);
            }
            BiomeTextureAction::Upload(index, path) => {
                set_biome_texture_override(app, index, Some(path.to_string_lossy().into_owned()));
            }
        }
    }
}

fn scatter_fields(
    ui: &mut egui::Ui,
    locale: crate::editor::cli::Locale,
    rules: &mut worldgen::ScatterRules,
) {
    widgets::top_row(ui, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let col = (ui.available_width() - gap * 2.0) / 3.0;
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Max instances"),
                    &mut rules.max_instances,
                    0,
                    u32::MAX,
                )
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Min distance (m)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.min_distance)
                            .range(0.0..=1000.0)
                            .speed(0.5)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Density %"),
                    &mut rules.density,
                    0,
                    100,
                )
            },
        );
    });
    ui.add_space(6.0);
    widgets::top_row(ui, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let col = (ui.available_width() - gap * 2.0) / 3.0;
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Max slope (°)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.max_slope_deg)
                            .range(0.0..=90.0)
                            .speed(1.0)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Min altitude (m)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.altitude_min)
                            .range(-1000.0..=10000.0)
                            .speed(1.0)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let width = ui.available_width();
                    ui.add_sized(
                        egui::vec2(width, FIELD_LABEL_HEIGHT),
                        egui::Label::new(
                            RichText::new(t(locale, "Max altitude (m)"))
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                    ui.add_sized(
                        egui::vec2(width, 24.0),
                        egui::DragValue::new(&mut rules.altitude_max)
                            .range(-1000.0..=10000.0)
                            .speed(1.0)
                            .custom_formatter(|value, _| format!("{value:.1}")),
                    );
                });
            },
        );
    });
    ui.add_space(6.0);
    widgets::top_row(ui, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let col = (ui.available_width() - gap * 2.0) / 3.0;
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Min scale %"),
                    &mut rules.scale_min,
                    0,
                    1000,
                )
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(col, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                uint_field_with_icon(
                    ui,
                    icons::CUBE,
                    &t(locale, "Max scale %"),
                    &mut rules.scale_max,
                    0,
                    1000,
                )
            },
        );
    });
    ui.add_space(6.0);
    widgets::top_row(ui, |ui| {
        widgets::switch_value(ui, &mut rules.random_rotation, "");
        ui.label(
            RichText::new(t(locale, "Random rotation"))
                .size(12.0)
                .color(theme::TEXT),
        );
        ui.add_space(8.0);
        widgets::switch_value(ui, &mut rules.cluster_enabled, "");
        ui.label(
            RichText::new(t(locale, "Clusters"))
                .size(12.0)
                .color(theme::TEXT),
        );
    });
    if rules.cluster_enabled {
        ui.add_space(6.0);
        widgets::top_row(ui, |ui| {
            ui.label(
                RichText::new(t(locale, "Cluster size"))
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.add(
                egui::DragValue::new(&mut rules.cluster_size)
                    .range(2..=1000)
                    .speed(1.0),
            );
        });
    }
}

fn distribute_blueprints(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    fieldset(
        ui,
        &t(locale, "Distribute across the world"),
        false,
        SIDE_PANEL_MIN_HEIGHT,
        |ui| {
            let active_indices: Vec<usize> = (0..5)
                .filter(|index| app.worldgen.panel.biomes[*index])
                .collect();
            if active_indices.is_empty() {
                ui.label(
                    RichText::new(t(locale, "Enable a biome to distribute environment models"))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                return;
            }
            if app.worldgen.library_path.is_none() {
                ui.label(
                    RichText::new(t(locale, "Worldgen plugin not installed"))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add_space(6.0);
            }

            egui::ScrollArea::vertical()
                .id_salt("worldgen_scatter_biomes_scroll")
                .max_height(460.0)
                .show(ui, |ui| {
                    let mut changed = false;
                    for biome_index in active_indices {
                        let biome_name = biome_texture_name(biome_index, locale);
                        let open = app.worldgen.open_scatter_biome == Some(biome_index);
                        let model_count =
                            app.worldgen.panel.biome_scatter_entries[biome_index].len();
                        let header = format!("{biome_name} ({model_count})");
                        let response = accordion::item(
                            ui,
                            egui::Id::new(("worldgen_scatter_biome", biome_index)),
                            0,
                            open,
                            |ui, openness| {
                                accordion::header(ui, icons::CUBE, &header, open, openness, 0)
                            },
                            |ui| {
                                let options = worldgen::worldgen_env_models_for_biome(biome_index);
                                if options.is_empty() {
                                    ui.label(
                                        RichText::new(t(
                                            locale,
                                            "No environment models available for this biome",
                                        ))
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED),
                                    );
                                    return;
                                }

                                if bootstrap_button(
                                    ui,
                                    icons::PLUS,
                                    &t(locale, "Add model"),
                                    Btn::Primary,
                                    110.0,
                                    true,
                                    false,
                                ) {
                                    let next_n =
                                        app.worldgen.panel.biome_scatter_entries[biome_index].len();
                                    let model_id = options
                                        .iter()
                                        .copied()
                                        .find(|candidate| {
                                            !app.worldgen.panel.biome_scatter_entries[biome_index]
                                                .iter()
                                                .any(|entry| entry.model_id == *candidate)
                                        })
                                        .unwrap_or(options[0]);
                                    app.worldgen.panel.biome_scatter_entries[biome_index].push(
                                        worldgen::BiomeScatterEntry {
                                            id: format!("wg-biome-{biome_index}-{next_n}"),
                                            model_id: model_id.to_string(),
                                            rules: worldgen::biome_scatter_rules(biome_index),
                                        },
                                    );
                                    changed = true;
                                }
                                ui.add_space(8.0);

                                let mut remove_at: Option<usize> = None;
                                let entries_len =
                                    app.worldgen.panel.biome_scatter_entries[biome_index].len();
                                let mut entry_index = 0usize;
                                while entry_index < entries_len {
                                    let entry_id = app.worldgen.panel.biome_scatter_entries
                                        [biome_index][entry_index]
                                        .id
                                        .clone();
                                    let selected_model = app.worldgen.panel.biome_scatter_entries
                                        [biome_index][entry_index]
                                        .model_id
                                        .clone();
                                    let selected_label =
                                        worldgen::worldgen_env_model(&selected_model)
                                            .map(|model| model.name.to_string())
                                            .unwrap_or_else(|| selected_model.clone());

                                    ui.horizontal(|ui| {
                                        egui::ComboBox::from_id_salt((
                                            "worldgen_biome_model_entry",
                                            biome_index,
                                            entry_id.as_str(),
                                        ))
                                        .width((ui.available_width() - 34.0).max(120.0))
                                        .selected_text(selected_label)
                                        .show_ui(
                                            ui,
                                            |ui| {
                                                for model_id in options {
                                                    let Some(model) =
                                                        worldgen::worldgen_env_model(model_id)
                                                    else {
                                                        continue;
                                                    };
                                                    let is_selected = selected_model == model.id;
                                                    if ui
                                                        .selectable_label(is_selected, model.name)
                                                        .clicked()
                                                    {
                                                        app.worldgen.panel.biome_scatter_entries
                                                            [biome_index][entry_index]
                                                            .model_id = model.id.to_string();
                                                        changed = true;
                                                    }
                                                }
                                            },
                                        );

                                        if widgets::icon_action(
                                            ui,
                                            icons::TRASH,
                                            20.0,
                                            theme::DANGER,
                                            &t(locale, "Remove model"),
                                        ) {
                                            remove_at = Some(entry_index);
                                        }
                                    });

                                    ui.add_space(4.0);
                                    let rules = &mut app.worldgen.panel.biome_scatter_entries
                                        [biome_index][entry_index]
                                        .rules;
                                    scatter_fields(ui, locale, rules);

                                    if entry_index + 1 < entries_len {
                                        ui.add_space(8.0);
                                        ui.separator();
                                        ui.add_space(4.0);
                                    }
                                    entry_index += 1;
                                }

                                if let Some(remove_at) = remove_at
                                    && remove_at
                                        < app.worldgen.panel.biome_scatter_entries[biome_index]
                                            .len()
                                {
                                    app.worldgen.panel.biome_scatter_entries[biome_index]
                                        .remove(remove_at);
                                    changed = true;
                                }
                            },
                        );
                        if response.clicked() {
                            app.worldgen.open_scatter_biome =
                                if open { None } else { Some(biome_index) };
                        }
                        ui.add_space(4.0);
                    }
                    if changed {
                        sync_biome_scatter_to_project(app);
                    }
                });
        },
    );
}

/// Dibuja el cuerpo en la ventana modal externa.
pub(crate) fn biome_texture_name_for_host(
    index: usize,
    locale: crate::editor::cli::Locale,
) -> String {
    biome_texture_name(index, locale)
}

fn biome_texture_name(index: usize, locale: crate::editor::cli::Locale) -> String {
    match index {
        0 => crate::editor::i18n::tr(locale, "Grassland").to_owned(),
        1 => crate::editor::i18n::tr(locale, "Forest").to_owned(),
        2 => crate::editor::i18n::tr(locale, "Snow").to_owned(),
        3 => crate::editor::i18n::tr(locale, "Desert").to_owned(),
        4 => crate::editor::i18n::tr(locale, "Volcanic").to_owned(),
        _ => format!("Biome {}", index + 1),
    }
}

fn show_biome_texture_modals(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;

    if let Some(index) = app.worldgen.biome_texture_remove_confirm {
        let mut close = false;
        let mut confirm = false;
        let name = biome_texture_name(index, locale);
        let modal = egui::Modal::new(egui::Id::new(("worldgen_biome_remove_modal", index)))
            .show(ui.ctx(), |ui| {
                ui.set_width(320.0);
                widgets::modal_title(ui, crate::editor::i18n::tr(locale, "Remove texture"));
                ui.add_space(8.0);
                widgets::body_text(
                    ui,
                    crate::editor::i18n::tr(
                        locale,
                        "Remove the assigned texture for this biome? The slot will show a placeholder.",
                    ),
                );
                ui.add_space(6.0);
                widgets::caption(ui, &name);
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::modal_button(
                            ui,
                            icons::TRASH,
                            crate::editor::i18n::tr(locale, "Remove"),
                            widgets::ModalButtonStyle::Danger,
                            110.0,
                            true,
                        ) {
                            confirm = true;
                        }
                        if widgets::modal_button(
                            ui,
                            icons::X,
                            crate::editor::i18n::tr(locale, "Cancel"),
                            widgets::ModalButtonStyle::Secondary,
                            100.0,
                            true,
                        ) {
                            close = true;
                        }
                    });
                });
            });
        if modal.should_close() {
            close = true;
        }
        if confirm {
            set_biome_texture_override(app, index, Some(String::new()));
            // Sin textura asociada: bloquear/desactivar bioma.
            if let Some(enabled) = app.worldgen.panel.biomes.get_mut(index) {
                *enabled = false;
            }
            app.worldgen.panel.biome_shares = worldgen::normalize_biome_shares(
                &app.worldgen.panel.biome_shares,
                &app.worldgen.panel.biomes,
            );
            close = true;
        }
        if close {
            app.worldgen.biome_texture_remove_confirm = None;
        }
    }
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
                BiomeTextureSource::Default(file) => format!("default:{file}"),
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

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    // Sync overrides desde proyecto cargado (persistencia).
    if !app.worldgen.biome_textures_synced {
        app.worldgen.panel.biome_texture_overrides =
            app.project_state.worldgen_biome_textures.clone();
        let entries: [Vec<worldgen::BiomeScatterEntry>; 5] =
            if let Some(saved) = &app.project_state.worldgen_biome_scatter {
                std::array::from_fn(|i| {
                    saved[i]
                        .iter()
                        .map(|entry| worldgen::BiomeScatterEntry {
                            id: format!("wg-biome-{i}-{}", entry.model_id),
                            model_id: entry.model_id.clone(),
                            rules: worldgen::ScatterRules {
                                max_instances: entry.max_instances,
                                density: entry.density,
                                min_distance: entry.min_distance,
                                altitude_min: entry.altitude_min,
                                altitude_max: entry.altitude_max,
                                max_slope_deg: entry.max_slope_deg,
                                scale_min: entry.scale_min,
                                scale_max: entry.scale_max,
                                random_rotation: entry.random_rotation,
                                cluster_enabled: entry.cluster_enabled,
                                cluster_size: entry.cluster_size,
                            },
                        })
                        .collect()
                })
            } else {
                worldgen::default_biome_scatter_entries(&app.worldgen.panel.biomes)
            };
        app.worldgen.panel.biome_scatter_entries =
            worldgen::normalize_biome_scatter_entries(&entries, &app.worldgen.panel.biomes);
        app.worldgen.biome_textures_synced = true;
    }
    if app.worldgen.library_path.is_none() {
        app.worldgen.library_path = crate::editor::plugin_runtime::worldgen_library_path();
    }
    let locale = app.cli.locale;

    // Controles más grandes: `DragValue` y `Slider` toman su altura de
    // `interact_size.y`, y el grosor del rail de `slider_rail_height`.
    ui.spacing_mut().interact_size.y = 26.0;
    ui.spacing_mut().slider_rail_height = 6.0;

    egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("worldgen_scroll")
                .show(ui, |ui| {
                    if app.worldgen.library_path.is_none() {
                        egui::Frame::new()
                            .fill(DANGER_BG)
                            .corner_radius(4)
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(RichText::new(t(locale, "Install the World Generator plugin first")).size(12.0).color(DANGER_TEXT));
                            });
                        ui.add_space(8.0);
                    }

                    // Los dos paneles van en la misma fila, como en el diseño
                    // original: terreno a la izquierda, blueprints a la derecha.
                    widgets::top_row(ui, |ui| {
                        let gap = ui.spacing().item_spacing.x;
                        let total = ui.available_width() - gap - 12.0;
                        ui.allocate_ui_with_layout(
                            egui::vec2(total * 0.694, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| terrain_configuration(ui, app),
                        );
                        ui.add_space(gap);
                        ui.allocate_ui_with_layout(
                            egui::vec2(total * 0.306, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| distribute_blueprints(ui, app),
                        );
                    });

                    if let Some(generation) = app.worldgen.generation {
                        ui.add_space(6.0);
                        generation_progress(ui, locale, generation);
                    }

                    ui.add_space(10.0);
                    widgets::top_row(ui, |ui| {
                        let label = if app.worldgen.distributing {
                            t(locale, "Distributing blueprints…")
                        } else if let Some(generation) = app.worldgen.generation {
                            match generation.phase {
                                worldgen::GenerationPhase::Scan => {
                                    if generation.total > 0 {
                                        format!("{} {}/{}", t(locale, "Scanning columns…"), generation.completed, generation.total)
                                    } else {
                                        t(locale, "Scanning columns…")
                                    }
                                }
                                worldgen::GenerationPhase::Mesh => format!(
                                    "{} {}/{}", t(locale, "Generating world…"), generation.completed, generation.total),
                            }
                        } else {
                            t(locale, "Generate world and distribute blueprints")
                        };
                        let busy = app.worldgen.inputs_locked();
                        // React: `btn-primary btn-sm flex-grow-1` + Stop/Clear fijos.
                        let side_width = 90.0;
                        let gap = ui.spacing().item_spacing.x;
                        let generate_width =
                            (ui.available_width() - side_width * 2.0 - gap * 2.0 - 12.0).max(160.0);
                        if bootstrap_button(ui, icons::PLAY, &label, Btn::Primary, generate_width, !busy, busy)
                        {
                            match app.worldgen.library_path.clone() {
                                None => app.worldgen.show_toast(
                                    worldgen::WorldGenToastKind::Error,
                                    t(locale, "Install the World Generator plugin first"),
                                ),
                                Some(path) => {
                                    app.worldgen.finish_handled = false;
                                    app.worldgen.clear_distribution();
                                    app.worldgen.toast = None;
                                    app.worldgen.generation = Some(worldgen::Generation {
                                        completed: 0, total: 0, phase: worldgen::GenerationPhase::Scan,
                                    });
                                    app.send_engine(json!({ "cmd": "world_gen_set_library_path", "path": path }));
                                    let config = app.worldgen.panel.config_json();
                                    app.send_engine(json!({ "cmd": "world_gen_set_config", "config_json": config }));
                                    app.send_engine(json!({
                                        "cmd": "world_gen_start",
                                        "replace_world": app.worldgen.panel.replace_world,
                                    }));
                                }
                            }
                        }
                        if bootstrap_button(ui, icons::STOP, &t(locale, "Stop"),
                            Btn::OutlineSecondary, side_width, busy, false)
                        {
                            app.worldgen.finish_handled = true;
                            app.worldgen.clear_distribution();
                            app.worldgen.generation = None;
                            app.worldgen.show_toast(
                                worldgen::WorldGenToastKind::Info,
                                t(locale, "Generation cancelled"),
                            );
                            app.send_engine(json!({ "cmd": "world_gen_stop" }));
                        }
                        if bootstrap_button(ui, icons::TRASH, &t(locale, "Clear"),
                            Btn::OutlineDanger, side_width,
                            app.worldgen.world_generated && !busy, false)
                        {
                            app.worldgen.world_generated = false;
                            app.worldgen.show_toast(
                                worldgen::WorldGenToastKind::Info,
                                t(locale, "World cleared"),
                            );
                            app.send_engine(json!({ "cmd": "world_gen_reset" }));
                        }
                    });
                });
        });

    let toast_expired = if let Some(toast) = app.worldgen.toast.as_mut() {
        let kind = match toast.kind {
            worldgen::WorldGenToastKind::Success => widgets::ToastKind::Success,
            worldgen::WorldGenToastKind::Error => widgets::ToastKind::Error,
            worldgen::WorldGenToastKind::Info => widgets::ToastKind::Info,
        };
        let message = localize_toast(locale, &toast.message);
        !widgets::floating_toast(ui, kind, &message, &mut toast.start_time)
    } else {
        false
    };
    if toast_expired {
        app.worldgen.toast = None;
    }

    show_biome_texture_modals(ui, app);

    worldgen::flush_commands(app);
}
