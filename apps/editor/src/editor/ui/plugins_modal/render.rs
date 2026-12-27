use egui::{Align, Color32, Layout, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugins::{self, CATALOG, DownloadProgress, PluginCatalogEntry};
use crate::editor::theme;

use super::layout::{
    BANNER_GAP, CARD_GAP, CARD_INSTALL_WIDTH, CARD_WIDTH, ICON_SIZE, MIN_CARD_HEIGHT, OUTER_MARGIN,
    OUTER_MARGIN_PX, PluginsCard, PluginsWindowLayout, card_width, is_installing, visible_cards,
};

const BLUE: Color32 = Color32::from_rgb(0x0d, 0x6e, 0xfd);
const GREEN: Color32 = Color32::from_rgb(0x19, 0x87, 0x54);
const RED: Color32 = Color32::from_rgb(0xdc, 0x35, 0x45);
const OUTLINE: Color32 = Color32::from_rgb(0x6c, 0x75, 0x7d);
const BADGE_BG: Color32 = Color32::from_rgb(0x6c, 0x75, 0x7d);

#[derive(Clone, Copy)]
enum ButtonKind {
    Primary,
    Success,
    OutlineDanger,
    OutlineSecondary,
}

fn styled_button(
    ui: &mut egui::Ui,
    label: &str,
    kind: ButtonKind,
    width: f32,
    enabled: bool,
) -> bool {
    let old = ui.style().as_ref().clone();
    {
        let style = ui.style_mut();
        let inactive = &mut style.visuals.widgets.inactive;
        let hovered = &mut style.visuals.widgets.hovered;
        let active = &mut style.visuals.widgets.active;
        let (fill, hover, text, stroke) = match kind {
            ButtonKind::Primary => (BLUE, BLUE, Color32::WHITE, BLUE),
            ButtonKind::Success => (GREEN, GREEN, Color32::WHITE, GREEN),
            ButtonKind::OutlineDanger => (
                Color32::TRANSPARENT,
                Color32::from_rgba_premultiplied(220, 53, 69, 30),
                RED,
                RED,
            ),
            ButtonKind::OutlineSecondary => (
                Color32::TRANSPARENT,
                Color32::from_rgba_premultiplied(108, 117, 125, 30),
                Color32::from_rgb(0xde, 0xe2, 0xf0),
                OUTLINE,
            ),
        };
        for state in [inactive, hovered, active] {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = egui::Stroke::new(1.0, stroke);
            state.fg_stroke.color = text;
            state.corner_radius = egui::CornerRadius::same(4);
        }
        hovered.weak_bg_fill = hover;
        hovered.bg_fill = hover;
        active.weak_bg_fill = hover;
        active.bg_fill = hover;
    }
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).size(12.0).strong())
            .min_size(egui::vec2(width, 26.0)),
    );
    *ui.style_mut() = old;
    response.clicked()
}

fn badge(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(BADGE_BG)
        .corner_radius(3)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(Color32::WHITE));
        });
}

/// Borde punteado de `.plugin-square-card--soon` (Bootstrap `border dashed`).
/// egui no tiene trazo discontinuo en `Stroke`, así que se pinta a mano.
fn paint_dashed_border(ui: &egui::Ui, rect: egui::Rect, color: Color32) {
    let path = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    for shape in egui::Shape::dashed_line(&path, egui::Stroke::new(1.0, color), 5.0, 4.0) {
        ui.painter().add(shape);
    }
}

/// Espejo de `pluginInstallStatusLabel` del renderer, por fase de descarga.
fn install_status_label(progress: Option<&DownloadProgress>, locale: Locale) -> String {
    match progress.map(|item| item.phase.as_str()) {
        Some("extracting") => tr(locale, "Installing…").to_string(),
        Some("preparing") => tr(locale, "Preparing assistant workspace…").to_string(),
        Some("artifact") => tr(locale, "Downloading…").to_string(),
        _ => tr(locale, "Preparing download…").to_string(),
    }
}

/// Height reserved for the title (two lines), so badges and actions line up.
const TITLE_SLOT_HEIGHT: f32 = 36.0;
/// Frame chrome around the card content: 8 + 12 margins and the 1 px stroke.
const CARD_CHROME_HEIGHT: f32 = 22.0;

/// Frame shared by every card. `min_content_height` is the tallest natural
/// content of the grid; returns the frame rect and this card's natural height.
fn card_frame(
    ui: &mut egui::Ui,
    card_width: f32,
    stroke: Color32,
    min_content_height: f32,
    content: impl FnOnce(&mut egui::Ui),
) -> (egui::Rect, f32) {
    let response = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(6)
        .inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(card_width - 26.0);
            content(ui);
            let natural = ui.min_rect().height();
            // `set_min_height` after the content would count from the cursor.
            let height = min_content_height.max(MIN_CARD_HEIGHT - CARD_CHROME_HEIGHT);
            ui.expand_to_include_y(ui.min_rect().top() + height);
            natural
        });
    (response.response.rect, response.inner)
}

fn text_width(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(
            text.to_string(),
            egui::FontId::proportional(size),
            theme::TEXT,
        )
        .size()
        .x
}

/// Row of exactly `width`, so the enclosing centred layout can centre it.
fn centered_row(ui: &mut egui::Ui, width: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, ui.spacing().interact_size.y),
        Layout::left_to_right(Align::Center),
        add_contents,
    );
}

/// Fixed-height title area; an empty one keeps untitled cards aligned.
fn title_slot(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), TITLE_SLOT_HEIGHT),
        Layout::top_down(Align::Center),
        |ui| {
            ui.set_min_height(TITLE_SLOT_HEIGHT);
            add_contents(ui);
        },
    );
}

fn title_text(title: &str) -> RichText {
    RichText::new(title).size(13.6).strong().color(theme::TEXT)
}

pub(super) fn plugin_card(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    entry: &PluginCatalogEntry,
    min_content_height: f32,
) -> (egui::Rect, f32) {
    let locale = app.cli.locale;
    let id = entry.id;
    let installed = app.plugins_modal.plugins.is_installed(id);
    let installing = is_installing(app, id);
    let install_available = crate::editor::plugin_runtime::plugin_install_available(id);
    let card_width = if installing {
        CARD_INSTALL_WIDTH
    } else {
        CARD_WIDTH
    };

    card_frame(ui, card_width, theme::BORDER, min_content_height, |ui| {
        ui.vertical_centered(|ui| {
            let glyph = if id == "world-gen" {
                icons::GLOBE
            } else if id == "texture-upscale" {
                icons::IMAGE
            } else {
                icons::ROBOT
            };
            icon_slot(ui, icon_font_size(id), glyph, theme::INFO);
            title_slot(ui, |ui| {
                let title = plugin_title(entry, locale);
                if id == "texture-upscale" {
                    // Info glyph right of the title: hover-only capsule
                    // with what the plugin does, which AI it runs and its
                    // size. Inert by design (no click action).
                    let width = text_width(ui, &title, 13.6)
                        + ui.spacing().item_spacing.x
                        + text_width(ui, icons::INFO, 14.0);
                    centered_row(ui, width, |ui| {
                        ui.label(title_text(&title));
                        ui.label(
                            RichText::new(icons::INFO)
                                .size(14.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .on_hover_text(texture_upscale_info_tooltip(locale));
                    });
                } else {
                    ui.label(title_text(&title));
                }
            });
            let version = format!("v{}", entry.version);
            let size = entry
                .size_label
                .split(" (")
                .next()
                .unwrap_or(entry.size_label);
            // 12 px: horizontal margins of the badge.
            let width = text_width(ui, &version, 11.0)
                + 12.0
                + ui.spacing().item_spacing.x
                + text_width(ui, size, 11.0);
            centered_row(ui, width, |ui| {
                badge(ui, &version);
                ui.label(RichText::new(size).size(11.0).color(theme::TEXT_MUTED));
            });
        });

        ui.add_space(8.0);
        if installing {
            let progress = app
                .plugins_modal
                .progress
                .as_ref()
                .filter(|item| item.plugin_id == id)
                .cloned();
            let indeterminate = progress
                .as_ref()
                .is_some_and(|item| item.phase == "extracting" || item.phase == "preparing");
            let percent = progress.as_ref().map(|p| p.overall_percent).unwrap_or(0);
            // Stacked: side by side they widened the card.
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(install_status_label(progress.as_ref(), locale))
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT),
                );
                if let Some(progress) = &progress {
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            format_bytes(progress.bytes_received),
                            format_bytes(progress.bytes_total)
                        ))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                    );
                }
            });
            let bar = ui.available_width();
            let bar_text = if indeterminate {
                "…".to_string()
            } else {
                format!("{percent}%")
            };
            ui.add(
                egui::ProgressBar::new(if indeterminate {
                    0.35
                } else {
                    percent as f32 / 100.0
                })
                .desired_width(bar)
                .text(
                    RichText::new(bar_text)
                        .size(10.4)
                        .strong()
                        .color(Color32::WHITE),
                )
                .animate(indeterminate),
            );
            ui.add_space(8.0);
            if styled_button(
                ui,
                tr(locale, "Cancel"),
                ButtonKind::OutlineSecondary,
                ui.available_width(),
                !app.plugins_modal.cancelling,
            ) {
                plugins::action(app, "cancel", json!({}));
            }
        } else {
            ui.vertical(|ui| {
                let width = ui.available_width();
                if !installed {
                    if install_available {
                        if styled_button(
                            ui,
                            tr(locale, "Install"),
                            ButtonKind::Primary,
                            width,
                            true,
                        ) {
                            app.plugins_modal.error = None;
                            app.plugins_modal.cancelling = false;
                            app.plugins_modal.progress = None;
                            app.plugins_modal.busy_id = Some(id.to_string());
                            plugins::action(app, "install", json!({ "plugin_id": id }));
                        }
                    } else {
                        let pending = tr(locale, "Publication pending");
                        let _ =
                            styled_button(ui, pending, ButtonKind::OutlineSecondary, width, false);
                        ui.label(
                            RichText::new(tr(locale, "The Linux artifact is not published yet."))
                                .size(10.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        if id == "world-gen"
                            && styled_button(
                                ui,
                                tr(locale, "Run plugin"),
                                ButtonKind::Success,
                                width,
                                true,
                            )
                        {
                            // El generador es nativo: se abre con la ruta de la DLL
                            // que el propio editor lee del state.json. Si se deja
                            // abierta la modal de plugins, al cerrar WorldGen
                            // vuelve a aparecer Plugins porque `sync_modal_window`
                            // prioriza WorldGen pero no limpia el flag anterior.
                            app.plugins_modal.open = false;
                            app.worldgen.library_path =
                                crate::editor::plugin_runtime::worldgen_library_path();
                            app.worldgen.open = true;
                        }
                        if id == "texture-upscale"
                            && styled_button(
                                ui,
                                tr(locale, "Run plugin"),
                                ButtonKind::Success,
                                width,
                                true,
                            )
                        {
                            app.plugins_modal.open = false;
                            app.texture_upscale.open = true;
                        }
                        if id != "world-gen"
                            && id != "texture-upscale"
                            && styled_button(
                                ui,
                                tr(locale, "Open"),
                                ButtonKind::Primary,
                                width,
                                true,
                            )
                        {
                            if let Some(path) = crate::editor::plugin_runtime::library_path_for(id)
                            {
                                match crate::editor::plugin_ui_modal::open_first_modal(&path) {
                                    Ok(state) => {
                                        app.plugins_modal.open = false;
                                        app.plugin_ui_modal = state;
                                    }
                                    Err(error) => {
                                        app.plugins_modal.error = Some(error);
                                    }
                                }
                            } else {
                                app.plugins_modal.error =
                                    Some(tr(locale, "Plugin library not found").to_string());
                            }
                        }
                        let uninstall_label = if id == "world-gen" {
                            tr(locale, "Delete plugin")
                        } else {
                            tr(locale, "Uninstall")
                        };
                        if styled_button(
                            ui,
                            uninstall_label,
                            ButtonKind::OutlineDanger,
                            width,
                            true,
                        ) {
                            app.plugins_modal.error = None;
                            app.plugins_modal.busy_id = Some(id.to_string());
                            plugins::action(app, "uninstall", json!({ "plugin_id": id }));
                        }
                    });
                }
            });
        }
    })
}

pub(super) fn plugin_title(entry: &PluginCatalogEntry, _locale: Locale) -> String {
    entry.name.to_string()
}

/// Fixed icon slot height: the 88 pt Phosphor line box measured in the
/// headless harness (layout height 106 px at ICON_SIZE for every glyph).
pub(super) const ICON_SLOT_HEIGHT: f32 = 106.0;

/// Per-icon font size calibrating measured ink height to GLOBE's 72 px at
/// 88 pt (harness: IMAGE ink 61 px × 72/61 ≈ 104 pt; ROBOT ink 75 px ×
/// 72/75 ≈ 84.5 → 85 pt). Same slot height for every card.
pub(super) fn icon_font_size(id: &str) -> f32 {
    match id {
        "texture-upscale" => 104.0,
        "world-gen" => ICON_SIZE,
        _ => 85.0,
    }
}

/// Icon painted centered in a fixed-height slot so the visible ink height
/// (not the font em box) matches across catalog icons.
fn icon_slot(ui: &mut egui::Ui, size: f32, glyph: &str, color: Color32) {
    let (rect, _response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ICON_SLOT_HEIGHT),
        egui::Sense::hover(),
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(size),
        color,
    );
}

/// ZIP size of the published texture-upscale v0.0.1 artifact (bytes,
/// measured from `dist/ai-upscale/rai-texture-upscale-0.0.1-win-x64.zip`).
pub(super) const TEXTURE_UPSCALE_DOWNLOAD_BYTES: u64 = 3_834_061;
/// Installed size of the same artifact (sum of uncompressed entries:
/// exe 6 161 408 + vcomp140 182 704 + x2 model 1 247 368 + x2 param 3 173
/// + plugin DLL 1 217 536 + licenses/json 10 565).
pub(super) const TEXTURE_UPSCALE_INSTALLED_BYTES: u64 = 8_822_754;

/// Decimal MB with `~` prefix, matching the catalog size label basis
/// (3 834 061 B = ~4 MB download; 8 822 754 B = ~9 MB installed).
pub(super) fn format_mb_decimal(bytes: u64) -> String {
    format!("~{:.0} MB", bytes as f64 / 1_000_000.0)
}

/// Multiline hover capsule for the texture-upscale card info icon:
/// what it does, which AI it runs, measured download/installed sizes
/// and the GPU/OS requirement. Composed from short translated lines.
pub(super) fn texture_upscale_info_tooltip(locale: Locale) -> String {
    let lines = [
        tr(
            locale,
            "Enhances and upscales textures of imported models with AI up to 4K, tier by tier, in a background queue with accept/reject review.",
        )
        .to_string(),
        tr(
            locale,
            "AI: Real-ESRGAN (ncnn-Vulkan) on your GPU via Vulkan. Included native ×2 model: realesr-animevideov3.",
        )
        .to_string(),
        format!(
            "{} {} · {} {}",
            tr(locale, "Download"),
            format_mb_decimal(TEXTURE_UPSCALE_DOWNLOAD_BYTES),
            tr(locale, "Installed on disk"),
            format_mb_decimal(TEXTURE_UPSCALE_INSTALLED_BYTES),
        ),
        tr(
            locale,
            "Needs a Vulkan GPU (4 GB VRAM recommended for large tiles; smaller tiles work with less). Windows x64; Linux build pending.",
        )
        .to_string(),
    ];
    lines.join("\n\n")
}

/// Espejo de `formatDownloadBytes` del renderer: — / GB / MB / KB.
fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "—".to_string();
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{:.1} MB", mb)
    } else {
        format!("{} KB", ((bytes as f64 / 1024.0).round() as u64).max(1))
    }
}

pub(super) fn coming_soon_card(
    ui: &mut egui::Ui,
    locale: Locale,
    title: Option<&str>,
    min_content_height: f32,
) -> (egui::Rect, f32) {
    // React `.plugin-square-card--soon`: opacidad 0.72 y borde dashed.
    let (rect, natural) = card_frame(
        ui,
        CARD_WIDTH,
        Color32::TRANSPARENT,
        min_content_height,
        |ui| {
            ui.set_opacity(0.72);
            ui.vertical_centered(|ui| {
                icon_slot(ui, 44.0, icons::HOURGLASS, theme::TEXT_MUTED);
                title_slot(ui, |ui| {
                    if let Some(title) = title {
                        ui.label(title_text(title));
                    }
                });
                let text = tr(locale, "Coming soon");
                let width = text_width(ui, text, 11.0) + 12.0;
                centered_row(ui, width, |ui| badge(ui, text));
            });
        },
    );
    paint_dashed_border(
        ui,
        rect,
        Color32::from_rgba_unmultiplied(0x6c, 0x75, 0x7d, 184),
    );
    (rect, natural)
}

/// Dibuja el cuerpo en la ventana modal externa y devuelve el alto real del
/// contenido (tarjetas + banners + marco), para que la ventana nativa crezca o
/// encoja al aparecer/desaparecer un mensaje sin recortar ni dejar hueco.
pub(crate) fn show_in_window(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    layout: PluginsWindowLayout,
) -> f32 {
    render_window(ui, app, layout).0
}

/// [`show_in_window`] plus the painted card rects, for the geometry tests.
pub(super) fn render_window(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    layout: PluginsWindowLayout,
) -> (f32, Vec<egui::Rect>) {
    let mut content_height = 0.0;
    let mut card_rects = Vec::new();

    egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(OUTER_MARGIN))
        .show(ui, |ui| {
            let scroll = egui::ScrollArea::vertical()
                .id_salt("plugins_scroll")
                .show(ui, |ui| {
                    card_rects = card_grid(ui, app, layout.columns.max(1));

                    // Banners al final del contenido, integrados en el tema:
                    // fondo danger sutil + borde + texto danger claro.
                    if let Some(error) = &app.plugins_modal.error {
                        ui.add_space(BANNER_GAP);
                        alert(
                            ui,
                            theme::DANGER.gamma_multiply(0.16),
                            theme::DANGER,
                            theme::METRIC_FPS_BAD,
                            error,
                        );
                    }
                    if let Some(error) = &app.plugins_modal.llm.error {
                        ui.add_space(BANNER_GAP);
                        alert(
                            ui,
                            theme::WARNING.gamma_multiply(0.15),
                            theme::WARNING,
                            theme::WARNING,
                            error,
                        );
                    }
                });
            content_height = scroll.content_size.y + 2.0 * OUTER_MARGIN_PX;
        });
    (content_height, card_rects)
}

/// Centred rows of equally tall cards. The list is the one that sizes the
/// window (`visible_cards` through `layout_for_app`): width = painted.
fn card_grid(ui: &mut egui::Ui, app: &mut EditorApp, columns: usize) -> Vec<egui::Rect> {
    let locale = app.cli.locale;
    let height_id = egui::Id::new("plugins_card_content_height");
    let shared = ui.data(|data| data.get_temp::<f32>(height_id).unwrap_or_default());
    let mut tallest = 0.0_f32;
    let mut rects = Vec::new();
    let cards = visible_cards();
    for (row_index, row) in cards.chunks(columns).enumerate() {
        if row_index > 0 {
            ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
        }
        super::super::widgets::top_row(ui, |ui| {
            // `item_spacing.x` (CARD_GAP) already separates the cards: adding
            // space between them would make the row wider than the window.
            let row_width: f32 = row.iter().map(|card| card_width(app, card)).sum::<f32>()
                + CARD_GAP * (row.len() - 1) as f32;
            let leading = (ui.available_width() - row_width) * 0.5;
            if leading > 0.0 {
                ui.add_space(leading);
            }
            for card in row {
                let width = card_width(app, card);
                let (rect, natural) = ui
                    .allocate_ui_with_layout(
                        egui::vec2(width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| match card {
                            PluginsCard::Catalog(index) => {
                                plugin_card(ui, app, &CATALOG[*index], shared)
                            }
                            PluginsCard::ComingSoonTitled => coming_soon_card(
                                ui,
                                locale,
                                Some(tr(locale, "2D frame generation AI")),
                                shared,
                            ),
                            PluginsCard::ComingSoonUntitled => {
                                coming_soon_card(ui, locale, None, shared)
                            }
                        },
                    )
                    .inner;
                tallest = tallest.max(natural);
                rects.push(rect);
            }
        });
    }
    if (tallest - shared).abs() > 0.5 {
        // Second pass in this same frame, with the new shared height.
        ui.data_mut(|data| data.insert_temp(height_id, tallest));
        ui.ctx().request_discard("plugin card height changed");
    }
    rects
}

fn alert(ui: &mut egui::Ui, background: Color32, stroke: Color32, text: Color32, message: &str) {
    egui::Frame::new()
        .fill(background)
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.label(RichText::new(message).size(12.0).color(text));
        });
}
