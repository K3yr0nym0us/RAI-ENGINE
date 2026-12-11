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

/// Nº de tarjetas que pinta la modal: catálogo real + placeholders.
pub(crate) fn card_count() -> usize {
    CATALOG.len() + PLACEHOLDER_CARD_COUNT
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

/// Columnas que caben en `max_width` (ancho útil de pantalla), mínimo 1.
fn columns_fit_in(max_width: f32) -> usize {
    let budget = max_width - 2.0 * OUTER_MARGIN_PX;
    if budget < CARD_WIDTH {
        return 1;
    }
    (((budget + CARD_GAP) / (CARD_WIDTH + CARD_GAP)).floor() as usize).max(1)
}

/// Única fuente del tamaño de la ventana: columnas = nº de tarjetas si caben
/// en `max_width` (con el máximo razonable de [`MAX_COLUMNS`]); si no, se
/// envuelve a filas. Una tarjeta en instalación ocupa
/// [`CARD_INSTALL_WIDTH`] en su fila, así que la ventana suma la diferencia.
pub(crate) fn window_layout_for_content(
    card_count: usize,
    any_installing: bool,
    message_visible: bool,
    max_width: f32,
) -> PluginsWindowLayout {
    let columns = if card_count == 0 {
        0
    } else {
        card_count.min(MAX_COLUMNS).min(columns_fit_in(max_width))
    };
    let rows = if columns == 0 {
        0
    } else {
        card_count.div_ceil(columns)
    };
    let installing_extra = if any_installing && columns > 0 {
        CARD_INSTALL_WIDTH - CARD_WIDTH
    } else {
        0.0
    };
    let width = 2.0 * OUTER_MARGIN_PX
        + if columns == 0 {
            CARD_WIDTH
        } else {
            columns as f32 * CARD_WIDTH + (columns - 1) as f32 * CARD_GAP + installing_extra
        };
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

/// Layout desde el estado actual (instalación en curso / mensajes visibles).
pub(crate) fn layout_for_app(app: &EditorApp, max_width: f32) -> PluginsWindowLayout {
    let any_installing = CATALOG.iter().any(|entry| is_installing(app, entry.id));
    let message_visible =
        app.plugins_modal.error.is_some() || app.plugins_modal.llm.error.is_some();
    window_layout_for_content(card_count(), any_installing, message_visible, max_width)
}

fn card_width_at(app: &EditorApp, index: usize) -> f32 {
    if index < CATALOG.len() && is_installing(app, CATALOG[index].id) {
        CARD_INSTALL_WIDTH
    } else {
        CARD_WIDTH
    }
}

fn plugin_card(ui: &mut egui::Ui, app: &mut EditorApp, entry: &PluginCatalogEntry) {
    let locale = app.cli.locale;
    let id = entry.id;
    let installed = app.plugins_modal.plugins.is_installed(id);
    let enabled = app.plugins_modal.plugins.is_enabled(id);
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
                if id == "world-gen" {
                    ui.label(
                        RichText::new(icons::GLOBE)
                            .size(ICON_SIZE)
                            .color(theme::INFO),
                    );
                } else {
                    ui.label(
                        RichText::new(icons::ROBOT)
                            .size(ICON_SIZE)
                            .color(theme::INFO),
                    );
                }
                ui.label(
                    RichText::new(plugin_title(entry, locale))
                        .size(13.6)
                        .strong()
                        .color(theme::TEXT),
                );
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
                            if id != "world-gen" {
                                // React: `.form-check.form-switch` (pastilla + label).
                                let mut enabled_value = enabled;
                                let label = tr(locale, "Enabled");
                                super::widgets::top_row(ui, |ui| {
                                    if super::widgets::switch_value(ui, &mut enabled_value, label) {
                                        plugins::action(
                                            app,
                                            "set_enabled",
                                            json!({ "plugin_id": id, "enabled": enabled_value }),
                                        );
                                    }
                                    ui.label(RichText::new(label).size(12.0).color(theme::TEXT));
                                });
                            }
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
                    let columns = layout.columns.max(1);
                    let total = card_count();
                    let mut index = 0;
                    while index < total {
                        if index > 0 {
                            ui.add_space(CARD_GAP);
                        }
                        let row_end = (index + columns).min(total);
                        super::widgets::top_row(ui, |ui| {
                            let row_width: f32 =
                                (index..row_end).map(|i| card_width_at(app, i)).sum::<f32>()
                                    + CARD_GAP * (row_end - index - 1) as f32;
                            let leading = (ui.available_width() - row_width) * 0.5;
                            if leading > 0.0 {
                                ui.add_space(leading);
                            }
                            for (offset, i) in (index..row_end).enumerate() {
                                if offset > 0 {
                                    ui.add_space(CARD_GAP);
                                }
                                let width = card_width_at(app, i);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if i < CATALOG.len() {
                                            plugin_card(ui, app, &CATALOG[i]);
                                        } else if i == CATALOG.len() {
                                            coming_soon_card(
                                                ui,
                                                locale,
                                                Some(tr(locale, "2D frame generation AI")),
                                            );
                                        } else {
                                            coming_soon_card(ui, locale, None);
                                        }
                                    },
                                );
                            }
                        });
                        index = row_end;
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

    #[test]
    fn three_cards_fit_one_row_without_a_phantom_column() {
        // 24 de marco + 3 × 200 de tarjeta + 2 gaps de 8: sin la 4ª columna
        // fantasma del antiguo ancho fijo de 848 px.
        let layout = window_layout_for_content(3, false, false, 1920.0);
        assert_eq!(layout.columns, 3);
        assert_eq!(layout.rows, 1);
        assert_eq!(layout.width, 640.0);
    }

    #[test]
    fn a_visible_message_grows_the_height_by_the_banner() {
        let plain = window_layout_for_content(3, false, false, 1920.0);
        let with_error = window_layout_for_content(3, false, true, 1920.0);
        assert_eq!(with_error.width, plain.width);
        assert_eq!(
            with_error.estimated_height - plain.estimated_height,
            BANNER_GAP + BANNER_ESTIMATED_HEIGHT
        );
        assert!(with_error.estimated_height > plain.estimated_height);
    }

    #[test]
    fn zero_and_future_card_counts_derive_their_size() {
        let empty = window_layout_for_content(0, false, false, 1920.0);
        assert_eq!(empty.columns, 0);
        assert_eq!(empty.rows, 0);
        assert_eq!(empty.width, 2.0 * OUTER_MARGIN_PX + CARD_WIDTH);

        // Pantalla ancha: máximo de 4 columnas y envoltura a una 2ª fila.
        let five = window_layout_for_content(5, false, false, 1920.0);
        assert_eq!(five.columns, 4);
        assert_eq!(five.rows, 2);
        assert_eq!(five.width, 848.0);

        // Pantalla estrecha: envuelve antes (3 columnas) aunque haya sitio
        // para el máximo en una pantalla típica.
        let five_narrow = window_layout_for_content(5, false, false, 700.0);
        assert_eq!(five_narrow.columns, 3);
        assert_eq!(five_narrow.rows, 2);
        assert_eq!(five_narrow.width, 640.0);

        let nine = window_layout_for_content(9, false, false, 1920.0);
        assert_eq!(nine.columns, 4);
        assert_eq!(nine.rows, 3);
    }

    #[test]
    fn installing_widens_the_row_by_the_extra_card_width() {
        let plain = window_layout_for_content(3, false, false, 1920.0);
        let installing = window_layout_for_content(3, true, false, 1920.0);
        assert_eq!(
            installing.width - plain.width,
            CARD_INSTALL_WIDTH - CARD_WIDTH
        );
        assert_eq!(installing.columns, plain.columns);
    }

    #[test]
    fn card_count_tracks_the_catalog_plus_placeholders() {
        assert_eq!(card_count(), CATALOG.len() + PLACEHOLDER_CARD_COUNT);
        // Y el layout de la app real (3 tarjetas hoy) no deja columna hueca.
        let app = EditorApp::new(crate::editor::cli::Cli::default());
        let layout = layout_for_app(&app, 1920.0);
        assert_eq!(layout.columns, card_count());
        assert_eq!(layout.rows, 1);
    }
}
