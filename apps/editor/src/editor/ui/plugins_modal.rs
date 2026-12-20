//! Contenido de la ventana nativa del catálogo de plugins.
//!
//! Tarjetas cuadradas de 200 px con icono 88 px, badge de versión y tamaño,
//! acciones de instalación con barra de progreso y tarjetas «Coming soon».

use egui::{Align, Color32, Layout, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugins::{self, CATALOG, DownloadProgress, PluginCatalogEntry};
use crate::editor::theme;

const CARD_WIDTH: f32 = 200.0;
const CARD_INSTALL_WIDTH: f32 = 220.0;
const MIN_CARD_HEIGHT: f32 = 200.0;
const ICON_SIZE: f32 = 88.0;
/// Gap entre tarjetas y entre filas de la rejilla.
const CARD_GAP: f32 = 8.0;
/// Margen del marco exterior de la ventana (`Margin::same(OUTER_MARGIN)`).
const OUTER_MARGIN: i8 = 12;
const OUTER_MARGIN_PX: f32 = 12.0;
/// Tarjetas «Coming soon» que siempre se pintan tras el catálogo real.
pub(crate) const PLACEHOLDER_CARD_COUNT: usize = 2;
/// Máximo de columnas en pantalla ancha: el diseño `lg` original era de
/// 4 tarjetas (848 px con el marco). Con más tarjetas se envuelve a 2+ filas.
const MAX_COLUMNS: usize = 4;
/// Alto estimado de la tarjeta más alta (icono + título + badge + acciones +
/// marco), por encima del mínimo de 200 px. Solo fija el tamaño inicial de la
/// ventana; el alto en caliente se mide del contenido real en cada frame.
const ESTIMATED_CARD_HEIGHT: f32 = 264.0;
/// Espacio entre las tarjetas y el banner inferior de aviso/error.
const BANNER_GAP: f32 = 8.0;
/// Alto estimado de un banner: márgenes 6 + 6 + dos líneas de texto.
const BANNER_ESTIMATED_HEIGHT: f32 = 44.0;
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

fn is_installing(app: &EditorApp, id: &str) -> bool {
    app.plugins_modal.busy_id.as_deref() == Some(id)
}

/// Una tarjeta que la modal realmente pinta, en orden de rejilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PluginsCard {
    /// Entrada del catálogo (índice en [`CATALOG`]).
    Catalog(usize),
    /// Placeholder «Coming soon» con título (2D frame generation AI).
    ComingSoonTitled,
    /// Placeholder «Coming soon» sin título (solo icono + badge).
    ComingSoonUntitled,
}

/// Única verdad de lo que se pinta: la consumen el bucle de pintado de
/// [`show_in_window`] y el cálculo de tamaño ([`layout_for_app`]). Hoy no hay
/// filtrado (todas las entradas del catálogo se pintan siempre; la plataforma
/// o la publicación solo afectan al botón dentro de `plugin_card`): si algún
/// día una card se oculta según estado/plataforma, ese filtro va aquí y el
/// ancho de la ventana lo seguirá sin tocar nada más.
pub(crate) fn visible_cards() -> Vec<PluginsCard> {
    let mut cards: Vec<PluginsCard> = CATALOG
        .iter()
        .enumerate()
        .map(|(index, _)| PluginsCard::Catalog(index))
        .collect();
    for placeholder in 0..PLACEHOLDER_CARD_COUNT {
        cards.push(if placeholder == 0 {
            PluginsCard::ComingSoonTitled
        } else {
            PluginsCard::ComingSoonUntitled
        });
    }
    cards
}

/// Nº de tarjetas realmente pintadas (para el tamaño inicial sin `app`).
pub(crate) fn card_count() -> usize {
    visible_cards().len()
}

/// Tamaño derivado del contenido de la ventana nativa de Plugins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PluginsWindowLayout {
    /// Ancho interior: columnas × ancho de tarjeta + gaps + marco exterior.
    pub width: f32,
    /// Alto estimado (tarjetas + banner si hay mensaje + marco). Es el tamaño
    /// inicial al crear la ventana; en caliente manda el alto medido.
    pub estimated_height: f32,
    pub columns: usize,
    pub rows: usize,
}

/// Ancho interior mínimo de la ventana: una tarjeta + marco exterior. Es el
/// `min_inner_size` de Plugins al crearla (no el genérico de 320 px).
pub(crate) const MIN_WINDOW_WIDTH_PX: f32 = 2.0 * OUTER_MARGIN_PX + CARD_WIDTH;

/// Columnas que caben en un ancho interior dado, mínimo 1:
/// `floor((inner − márgenes + gap) / (ancho_card + gap))`.
fn columns_fit_in(inner_width: f32) -> usize {
    let budget = inner_width - 2.0 * OUTER_MARGIN_PX;
    if budget < CARD_WIDTH {
        return 1;
    }
    (((budget + CARD_GAP) / (CARD_WIDTH + CARD_GAP)).floor() as usize).max(1)
}

/// Ancho de la fila pintada más ancha al cortar `card_widths` en `columns`.
fn widest_row_width(card_widths: &[f32], columns: usize) -> f32 {
    if columns == 0 || card_widths.is_empty() {
        return CARD_WIDTH;
    }
    card_widths
        .chunks(columns)
        .map(|row| row.iter().sum::<f32>() + CARD_GAP * (row.len() - 1) as f32)
        .fold(0.0_f32, f32::max)
}

/// Baja columnas hasta que la fila más ancha quepa en `available` (sin
/// recorte): una card instalando (220) en una fila pensada para 200×n.
fn shrink_columns_to_fit(card_widths: &[f32], mut columns: usize, available: f32) -> usize {
    while columns > 1 && widest_row_width(card_widths, columns) > available {
        columns -= 1;
    }
    columns
}

/// Layout con columnas ya decididas: filas, ancho de la fila más ancha
/// pintada y alto estimado (banner si hay mensaje).
fn layout_with_columns(
    card_widths: &[f32],
    message_visible: bool,
    columns: usize,
) -> PluginsWindowLayout {
    let rows = if columns == 0 {
        0
    } else {
        card_widths.len().div_ceil(columns)
    };
    let width = 2.0 * OUTER_MARGIN_PX + widest_row_width(card_widths, columns);
    let rows_height = if rows == 0 {
        ESTIMATED_CARD_HEIGHT
    } else {
        rows as f32 * ESTIMATED_CARD_HEIGHT + (rows - 1) as f32 * CARD_GAP
    };
    let banner = if message_visible {
        BANNER_GAP + BANNER_ESTIMATED_HEIGHT
    } else {
        0.0
    };
    PluginsWindowLayout {
        width,
        estimated_height: 2.0 * OUTER_MARGIN_PX + rows_height + banner,
        columns,
        rows,
    }
}

/// Única fuente del tamaño de la ventana: columnas = nº de tarjetas pintadas
/// si caben en `max_width` (con el máximo razonable de [`MAX_COLUMNS`]); si
/// no, se envuelve a filas. El ancho es el de la fila realmente pintada más
/// ancha (suma de `card_widths` por fila + gaps + marco), así que una tarjeta
/// en instalación ([`CARD_INSTALL_WIDTH`]) solo ensancha si su fila manda.
pub(crate) fn window_layout_for_content(
    card_widths: &[f32],
    message_visible: bool,
    max_width: f32,
) -> PluginsWindowLayout {
    let columns = if card_widths.is_empty() {
        0
    } else {
        card_widths
            .len()
            .min(MAX_COLUMNS)
            .min(columns_fit_in(max_width))
    };
    let columns = shrink_columns_to_fit(
        card_widths,
        columns,
        (max_width - 2.0 * OUTER_MARGIN_PX).max(0.0),
    );
    layout_with_columns(card_widths, message_visible, columns)
}

/// Layout flex: columnas derivadas del ancho interior **vigente** de la
/// ventana (`window_layout_for_content` manda solo en modo auto y al crear).
/// `clamp(floor((inner − márgenes + gap) / (ancho_card + gap)), 1, 4)` y
/// `≤ nº de cards`, sin recorte: si la fila más ancha no cabe (instalando),
/// se baja una columna. El `width` devuelto es el de la fila pintada más
/// ancha (≤ `inner_width` salvo con una sola card más ancha que el hueco);
/// en modo manual `fit_to_content` no lo impone, manda el ancho del usuario.
pub(crate) fn window_layout_for_inner_width(
    card_widths: &[f32],
    message_visible: bool,
    inner_width: f32,
) -> PluginsWindowLayout {
    let columns = if card_widths.is_empty() {
        0
    } else {
        card_widths
            .len()
            .min(MAX_COLUMNS)
            .min(columns_fit_in(inner_width))
    };
    let columns = shrink_columns_to_fit(
        card_widths,
        columns,
        (inner_width - 2.0 * OUTER_MARGIN_PX).max(0.0),
    );
    layout_with_columns(card_widths, message_visible, columns)
}

/// Ancho que ocupa al pintarla cada tarjeta visible (instalando: 220).
fn card_width(app: &EditorApp, card: &PluginsCard) -> f32 {
    match card {
        PluginsCard::Catalog(index) if is_installing(app, CATALOG[*index].id) => CARD_INSTALL_WIDTH,
        _ => CARD_WIDTH,
    }
}

/// Anchos pintados de las tarjetas visibles, en orden. Es la «firma de
/// contenido» para el ancho (nº de cards + card instalando) que usa
/// `ModalWindow` para decidir auto-fit vs. ancho manual.
pub(crate) fn card_widths_for_app(app: &EditorApp) -> Vec<f32> {
    visible_cards()
        .iter()
        .map(|card| card_width(app, card))
        .collect()
}

/// ¿Se pinta algún banner (error de plugin o aviso del LLM)? Solo afecta al
/// alto (medido en caliente), nunca al ancho.
pub(crate) fn message_visible(app: &EditorApp) -> bool {
    app.plugins_modal.error.is_some() || app.plugins_modal.llm.error.is_some()
}

/// Layout desde el estado actual: las tarjetas y anchos son exactamente los
/// que va a pintar [`show_in_window`] (misma lista, mismo `card_width`).
pub(crate) fn layout_for_app(app: &EditorApp, max_width: f32) -> PluginsWindowLayout {
    let card_widths = card_widths_for_app(app);
    window_layout_for_content(&card_widths, message_visible(app), max_width)
}

/// Layout para crear la ventana (sin `app` aún): anchos nominales de las
/// tarjetas visibles; el primer frame ya reajusta con [`layout_for_app`].
pub(crate) fn initial_layout(max_width: f32) -> PluginsWindowLayout {
    let card_widths = vec![CARD_WIDTH; card_count()];
    window_layout_for_content(&card_widths, false, max_width)
}

fn plugin_card(ui: &mut egui::Ui, app: &mut EditorApp, entry: &PluginCatalogEntry) {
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

    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(6)
        .inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(card_width - 26.0);
            // CSS: `.plugin-square-card { min-height: 200px }`. El Frame suma
            // 8 px arriba + 12 abajo, así que el contenido necesita 180 px.
            ui.set_min_height(MIN_CARD_HEIGHT - 20.0);
            ui.vertical_centered(|ui| {
                let glyph = if id == "world-gen" {
                    icons::GLOBE
                } else if id == "texture-upscale" {
                    icons::IMAGE
                } else {
                    icons::ROBOT
                };
                icon_slot(ui, id, glyph);
                if id == "texture-upscale" {
                    // Info glyph right of the title: hover-only capsule with
                    // what the plugin does, which AI it runs and its size.
                    // Inert by design (no click action). Plain horizontal:
                    // `horizontal_centered` inflated this card to the row
                    // height in harness measurements (304 vs 252 px).
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(plugin_title(entry, locale))
                                .size(13.6)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new(icons::INFO)
                                .size(14.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .on_hover_text(texture_upscale_info_tooltip(locale));
                    });
                } else {
                    ui.label(
                        RichText::new(plugin_title(entry, locale))
                            .size(13.6)
                            .strong()
                            .color(theme::TEXT),
                    );
                }
                ui.horizontal(|ui| {
                    badge(ui, &format!("v{}", entry.version));
                    ui.label(
                        RichText::new(
                            entry
                                .size_label
                                .split(" (")
                                .next()
                                .unwrap_or(entry.size_label),
                        )
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                    );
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
                // React: `.plugin-install-progress` coloca la fase a la
                // izquierda y los bytes a la derecha en la misma fila sobre la
                // barra; el porcentaje se escribe dentro de la barra.
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(install_status_label(progress.as_ref(), locale))
                            .size(12.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                            let _ = styled_button(
                                ui,
                                pending,
                                ButtonKind::OutlineSecondary,
                                width,
                                false,
                            );
                            ui.label(
                                RichText::new(tr(
                                    locale,
                                    "The Linux artifact is not published yet.",
                                ))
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
                                if let Some(path) =
                                    crate::editor::plugin_runtime::library_path_for(id)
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
        });
}

fn plugin_title(entry: &PluginCatalogEntry, _locale: Locale) -> String {
    entry.name.to_string()
}

/// Fixed icon slot height: the 88 pt Phosphor line box measured in the
/// headless harness (layout height 106 px at ICON_SIZE for every glyph).
const ICON_SLOT_HEIGHT: f32 = 106.0;

/// Per-icon font size calibrating measured ink height to GLOBE's 72 px at
/// 88 pt (harness: IMAGE ink 61 px × 72/61 ≈ 104 pt; ROBOT ink 75 px ×
/// 72/75 ≈ 84.5 → 85 pt). Same slot height for every card.
fn icon_font_size(id: &str) -> f32 {
    match id {
        "texture-upscale" => 104.0,
        "world-gen" => ICON_SIZE,
        _ => 85.0,
    }
}

/// Icon painted centered in a fixed-height slot so the visible ink height
/// (not the font em box) matches across catalog icons.
fn icon_slot(ui: &mut egui::Ui, id: &str, glyph: &str) {
    let (rect, _response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ICON_SLOT_HEIGHT),
        egui::Sense::hover(),
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(icon_font_size(id)),
        theme::INFO,
    );
}

/// ZIP size of the published texture-upscale v1.1.0 artifact (bytes,
/// measured from `dist/ai-upscale/rai-texture-upscale-1.1.0-win-x64.zip`:
/// compressed entries sum 41 965 124 + ZIP headers).
const TEXTURE_UPSCALE_DOWNLOAD_BYTES: u64 = 41_966_848;
/// Installed size of the same artifact (sum of uncompressed entries:
/// exe 6 161 408 + vcomp140 182 704 + x4plus 33 540 549 + anime 8 973 790
/// + plugin DLL 1 109 504 + licenses/json 10 515).
const TEXTURE_UPSCALE_INSTALLED_BYTES: u64 = 49_978_470;

/// Decimal MB with `~` prefix, matching the catalog size label basis
/// (41 966 848 B = ~42 MB download; 49 978 470 B = ~50 MB installed).
fn format_mb_decimal(bytes: u64) -> String {
    format!("~{:.0} MB", bytes as f64 / 1_000_000.0)
}

/// Multiline hover capsule for the texture-upscale card info icon:
/// what it does, which AI it runs, measured download/installed sizes
/// and the GPU/OS requirement. Composed from short translated lines.
fn texture_upscale_info_tooltip(locale: Locale) -> String {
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

fn coming_soon_card(ui: &mut egui::Ui, locale: Locale, title: Option<&str>) {
    // React `.plugin-square-card--soon`: opacidad 0.72 y borde dashed.
    let response = egui::Frame::new()
        .corner_radius(6)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(CARD_WIDTH - 26.0);
            ui.set_min_height(MIN_CARD_HEIGHT - 24.0);
            ui.set_opacity(0.72);
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(icons::HOURGLASS)
                        .size(if title.is_some() { 40.0 } else { 44.0 })
                        .color(theme::TEXT_MUTED),
                );
                if let Some(title) = title {
                    ui.label(RichText::new(title).size(13.6).strong().color(theme::TEXT));
                }
                ui.add_space(4.0);
                badge(ui, tr(locale, "Coming soon"));
                ui.add_space(16.0);
            });
        });
    paint_dashed_border(
        ui,
        response.response.rect,
        Color32::from_rgba_unmultiplied(0x6c, 0x75, 0x7d, 184),
    );
}

/// Dibuja el cuerpo en la ventana modal externa y devuelve el alto real del
/// contenido (tarjetas + banners + marco), para que la ventana nativa crezca o
/// encoja al aparecer/desaparecer un mensaje sin recortar ni dejar hueco.
pub(crate) fn show_in_window(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    layout: PluginsWindowLayout,
) -> f32 {
    let locale = app.cli.locale;
    let mut content_height = 0.0;

    egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(OUTER_MARGIN))
        .show(ui, |ui| {
            let scroll = egui::ScrollArea::vertical()
                .id_salt("plugins_scroll")
                .show(ui, |ui| {
                    // React: `.plugins-modal-grid` = flex + space-evenly con
                    // tarjetas de 200 px. `horizontal()` centra cada hijo en un
                    // row que crece hacia abajo (efecto escalera); con
                    // `horizontal_top` todas comparten la misma línea base.
                    // Las filas se cortan con las columnas del layout derivado
                    // del contenido (una fila hoy; dos si no cabe en pantalla).
                    // La lista es la misma que dimensiona la ventana
                    // (`visible_cards` vía `layout_for_app`): ancho = pintado.
                    let columns = layout.columns.max(1);
                    let cards = visible_cards();
                    for (row_index, row) in cards.chunks(columns).enumerate() {
                        if row_index > 0 {
                            ui.add_space(CARD_GAP);
                        }
                        super::widgets::top_row(ui, |ui| {
                            let row_width: f32 =
                                row.iter().map(|card| card_width(app, card)).sum::<f32>()
                                    + CARD_GAP * (row.len() - 1) as f32;
                            let leading = (ui.available_width() - row_width) * 0.5;
                            if leading > 0.0 {
                                ui.add_space(leading);
                            }
                            for (offset, card) in row.iter().enumerate() {
                                if offset > 0 {
                                    ui.add_space(CARD_GAP);
                                }
                                let width = card_width(app, card);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| match card {
                                        PluginsCard::Catalog(index) => {
                                            plugin_card(ui, app, &CATALOG[*index])
                                        }
                                        PluginsCard::ComingSoonTitled => coming_soon_card(
                                            ui,
                                            locale,
                                            Some(tr(locale, "2D frame generation AI")),
                                        ),
                                        PluginsCard::ComingSoonUntitled => {
                                            coming_soon_card(ui, locale, None)
                                        }
                                    },
                                );
                            }
                        });
                    }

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
    content_height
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

#[cfg(test)]
mod tests {
    use super::*;

    fn nominal_widths(count: usize) -> Vec<f32> {
        vec![CARD_WIDTH; count]
    }

    #[test]
    fn three_cards_fit_one_row_without_a_phantom_column() {
        // 24 de marco + 3 × 200 de tarjeta + 2 gaps de 8: sin la 4ª columna
        // fantasma del antiguo ancho fijo de 848 px.
        let layout = window_layout_for_content(&nominal_widths(3), false, 1920.0);
        assert_eq!(layout.columns, 3);
        assert_eq!(layout.rows, 1);
        assert_eq!(layout.width, 640.0);
    }

    #[test]
    fn a_visible_message_grows_the_height_by_the_banner() {
        let plain = window_layout_for_content(&nominal_widths(3), false, 1920.0);
        let with_error = window_layout_for_content(&nominal_widths(3), true, 1920.0);
        assert_eq!(with_error.width, plain.width);
        assert_eq!(
            with_error.estimated_height - plain.estimated_height,
            BANNER_GAP + BANNER_ESTIMATED_HEIGHT
        );
        assert!(with_error.estimated_height > plain.estimated_height);
    }

    #[test]
    fn zero_and_future_card_counts_derive_their_size() {
        let empty = window_layout_for_content(&[], false, 1920.0);
        assert_eq!(empty.columns, 0);
        assert_eq!(empty.rows, 0);
        assert_eq!(empty.width, 2.0 * OUTER_MARGIN_PX + CARD_WIDTH);

        // Pantalla ancha: máximo de 4 columnas y envoltura a una 2ª fila.
        let five = window_layout_for_content(&nominal_widths(5), false, 1920.0);
        assert_eq!(five.columns, 4);
        assert_eq!(five.rows, 2);
        assert_eq!(five.width, 848.0);

        // Pantalla estrecha: envuelve antes (3 columnas) aunque haya sitio
        // para el máximo en una pantalla típica.
        let five_narrow = window_layout_for_content(&nominal_widths(5), false, 700.0);
        assert_eq!(five_narrow.columns, 3);
        assert_eq!(five_narrow.rows, 2);
        assert_eq!(five_narrow.width, 640.0);

        let nine = window_layout_for_content(&nominal_widths(9), false, 1920.0);
        assert_eq!(nine.columns, 4);
        assert_eq!(nine.rows, 3);
    }

    #[test]
    fn installing_widens_only_the_row_that_contains_it() {
        let plain = window_layout_for_content(&nominal_widths(3), false, 1920.0);
        let installing =
            window_layout_for_content(&[CARD_INSTALL_WIDTH, CARD_WIDTH, CARD_WIDTH], false, 1920.0);
        assert_eq!(
            installing.width - plain.width,
            CARD_INSTALL_WIDTH - CARD_WIDTH
        );
        assert_eq!(installing.columns, plain.columns);

        // Instalando en la 2ª fila (3 columnas en pantalla estrecha): la 1ª
        // fila (3 × 200) sigue mandando; la ventana no suma los 20 px.
        let second_row = window_layout_for_content(
            &[CARD_WIDTH, CARD_WIDTH, CARD_WIDTH, CARD_INSTALL_WIDTH],
            false,
            700.0,
        );
        assert_eq!(second_row.columns, 3);
        assert_eq!(second_row.rows, 2);
        assert_eq!(second_row.width, 640.0);
    }

    #[test]
    fn texture_upscale_title_has_no_parenthesised_suffix() {
        let entry = CATALOG
            .iter()
            .find(|entry| entry.id == "texture-upscale")
            .expect("texture-upscale catalog entry");
        assert_eq!(plugin_title(entry, Locale::default()), "AI Texture Upscale");
        assert!(!entry.name.contains('('));
    }

    #[test]
    fn texture_upscale_info_tooltip_states_ai_and_measured_sizes() {
        let tooltip = texture_upscale_info_tooltip(Locale::parse("en"));
        // What it does + which AI it is.
        assert!(tooltip.contains("Real-ESRGAN (ncnn-Vulkan)"), "{tooltip}");
        assert!(tooltip.contains("realesr-animevideov3"), "{tooltip}");
        // Measured from the real v1.1.0 ZIP: 41 966 848 B download,
        // 49 978 470 B installed (decimal MB, same basis as the badge).
        assert_eq!(format_mb_decimal(TEXTURE_UPSCALE_DOWNLOAD_BYTES), "~42 MB");
        assert_eq!(format_mb_decimal(TEXTURE_UPSCALE_INSTALLED_BYTES), "~50 MB");
        assert!(tooltip.contains("~42 MB"), "{tooltip}");
        assert!(tooltip.contains("~50 MB"), "{tooltip}");
        // Multiline capsule (four blocks separated by blank lines).
        assert_eq!(tooltip.split("\n\n").count(), 4);
    }

    #[test]
    fn card_count_tracks_the_catalog_plus_placeholders() {
        assert_eq!(card_count(), CATALOG.len() + PLACEHOLDER_CARD_COUNT);
        assert_eq!(card_count(), visible_cards().len());
        // Y el layout de la app real no deja columna hueca: el ancho es el de
        // la fila pintada (suma de `card_width` de las tarjetas visibles).
        let app = EditorApp::new(crate::editor::cli::Cli::default());
        let layout = layout_for_app(&app, 1920.0);
        assert_eq!(layout.columns, card_count());
        assert_eq!(layout.rows, 1);
        let painted_row: f32 = visible_cards()
            .iter()
            .map(|card| card_width(&app, card))
            .sum::<f32>()
            + CARD_GAP * (card_count() - 1) as f32;
        assert_eq!(layout.width, 2.0 * OUTER_MARGIN_PX + painted_row);
    }

    #[test]
    fn sizing_uses_the_painted_cards_in_representative_states() {
        // La lista visible es el catálogo completo + placeholders (el primero
        // con título): es la misma que pinta `show_in_window`.
        let cards = visible_cards();
        assert_eq!(cards.len(), CATALOG.len() + PLACEHOLDER_CARD_COUNT);
        assert_eq!(cards[CATALOG.len()], PluginsCard::ComingSoonTitled);
        assert!(
            cards[CATALOG.len() + 1..]
                .iter()
                .all(|card| *card == PluginsCard::ComingSoonUntitled)
        );

        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let plain = layout_for_app(&app, 1920.0);

        // Instalando una card del catálogo: su fila se ensancha (220 px) y la
        // ventana sigue en el acto; columnas/filas no cambian.
        app.plugins_modal.busy_id = Some("texture-upscale".to_string());
        let installing = layout_for_app(&app, 1920.0);
        assert_eq!(
            installing.width - plain.width,
            CARD_INSTALL_WIDTH - CARD_WIDTH
        );
        assert_eq!(installing.columns, plain.columns);
        assert_eq!(installing.rows, plain.rows);

        // Mensaje visible: el ancho no se toca; solo crece el alto estimado.
        app.plugins_modal.busy_id = None;
        app.plugins_modal.error = Some("invalid plugin.json".to_string());
        let with_error = layout_for_app(&app, 1920.0);
        assert_eq!(with_error.width, plain.width);
        assert_eq!(
            with_error.estimated_height - plain.estimated_height,
            BANNER_GAP + BANNER_ESTIMATED_HEIGHT
        );
    }

    #[test]
    fn flex_layout_wraps_from_the_current_inner_width() {
        // (a) Ancho auto para 4 en fila (848): la 5ª envuelve, la 9ª también.
        let five = window_layout_for_inner_width(&nominal_widths(5), false, 848.0);
        assert_eq!((five.columns, five.rows), (4, 2));
        let nine = window_layout_for_inner_width(&nominal_widths(9), false, 848.0);
        assert_eq!((nine.columns, nine.rows), (4, 3));

        // (b) Estrechar la ventana baja columnas y sube filas sin recorte:
        // el ancho de la fila pintada nunca supera el interior disponible.
        for (inner, columns, rows) in [(640.0, 3, 2), (432.0, 2, 2), (224.0, 1, 4)] {
            let layout = window_layout_for_inner_width(&nominal_widths(4), false, inner);
            assert_eq!(
                (layout.columns, layout.rows),
                (columns, rows),
                "inner {inner}"
            );
            assert!(
                layout.width <= inner,
                "fila recortada: {} > {inner}",
                layout.width
            );
        }

        // (c) Al volver a ensanchar, regresa a 4 en fila.
        let wide_again = window_layout_for_inner_width(&nominal_widths(4), false, 848.0);
        assert_eq!((wide_again.columns, wide_again.rows), (4, 1));

        // (d) Flex con una card instalando (220) en un ancho justo para 4×200:
        // su fila no cabe (844 > 824), así que baja a 3 columnas sin recorte;
        // en auto-fit sigue mandando su fila (test anterior).
        let installing = window_layout_for_inner_width(
            &[CARD_INSTALL_WIDTH, CARD_WIDTH, CARD_WIDTH, CARD_WIDTH],
            false,
            848.0,
        );
        assert_eq!((installing.columns, installing.rows), (3, 2));
        assert!(installing.width <= 848.0);
    }

    /// Regression (headless harness): catalog icons must paint the same
    /// ink height and installed cards the same natural height, so no card
    /// shows a larger icon→title gap or empty space under its buttons.
    /// Measured before the fix: ink GLOBE 72 vs IMAGE 61 vs ROBOT 75 px
    /// at 88 pt; natural heights world-gen 252 vs texture-upscale 304 px
    /// (title row in `horizontal_centered` inflated the texture card).
    #[test]
    fn catalog_icons_ink_and_installed_card_heights_match() {
        let ctx = egui::Context::default();
        crate::editor::theme::apply(&ctx);
        let mut ink_heights: Vec<(&str, f32)> = Vec::new();
        for _frame in 0..3 {
            ink_heights.clear();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.label("warmup");
                for (name, glyph, id) in [
                    ("GLOBE", icons::GLOBE, "world-gen"),
                    ("IMAGE", icons::IMAGE, "texture-upscale"),
                    ("ROBOT", icons::ROBOT, "other"),
                ] {
                    let layout = ui.painter().layout_no_wrap(
                        glyph.to_string(),
                        egui::FontId::proportional(icon_font_size(id)),
                        egui::Color32::WHITE,
                    );
                    ink_heights.push((name, layout.rows[0].glyphs[0].uv_rect.size.y));
                }
            });
            output.textures_delta.clear();
        }
        let min_ink = ink_heights.iter().map(|(_, h)| *h).fold(f32::MAX, f32::min);
        let max_ink = ink_heights.iter().map(|(_, h)| *h).fold(f32::MIN, f32::max);
        assert!(
            max_ink - min_ink <= 3.0,
            "calibrated ink heights must match within 3px: {ink_heights:?}"
        );

        // Natural card heights in fresh contexts (no order artifacts).
        let mut heights = Vec::new();
        for id in ["world-gen", "texture-upscale"] {
            let fresh = egui::Context::default();
            crate::editor::theme::apply(&fresh);
            let mut app = EditorApp::new(crate::editor::cli::Cli::default());
            app.plugins_modal.plugins = crate::editor::plugins::PluginsState::from_value(
                &json!({ "installed": { "world-gen": {}, "texture-upscale": {} }, "enabled": [] }),
            );
            let mut h = 0.0;
            for _ in 0..3 {
                let mut out = fresh.run_ui(Default::default(), |ui| {
                    ui.vertical(|ui| {
                        let entry = CATALOG.iter().find(|e| e.id == id).expect("entry");
                        let top = ui.cursor().top();
                        plugin_card(ui, &mut app, entry);
                        h = ui.cursor().top() - top;
                    });
                });
                out.textures_delta.clear();
            }
            heights.push((id, h));
        }
        // Coming-soon card in the same row: measured for the report (the
        // row height is the max; installed cards must not sit far below it).
        let fresh = egui::Context::default();
        crate::editor::theme::apply(&fresh);
        let mut coming_soon_h = 0.0;
        for _ in 0..3 {
            let mut out = fresh.run_ui(Default::default(), |ui| {
                ui.vertical(|ui| {
                    let top = ui.cursor().top();
                    coming_soon_card(ui, Locale::default(), Some("2D frame generation AI"));
                    coming_soon_h = ui.cursor().top() - top;
                });
            });
            out.textures_delta.clear();
        }
        let diff = (heights[0].1 - heights[1].1).abs();
        assert!(
            diff <= 2.0,
            "installed card heights must match within 2px: {heights:?} coming_soon={coming_soon_h}"
        );
        eprintln!("coming_soon_h={coming_soon_h:.1}");
        eprintln!(
            "measured ink={ink_heights:?} card_heights={heights:?} slot_h={ICON_SLOT_HEIGHT}"
        );
    }
}
