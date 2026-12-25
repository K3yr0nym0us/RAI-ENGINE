//! Contenido de la ventana nativa «Build game»: selector de plataforma con
//! cards estilo launcher (icono centrado, badge, título y descripción) y
//! carpeta de salida. Es una ventana nativa independiente (`NativeModal::
//! BuildGame` en modal_window.rs), nunca un overlay sobre el frame principal:
//! al confirmar, el job de cook+instalador corre en segundo plano y el progreso
//! queda en la consola (`app/build.rs`).

use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::AndroidPreflightStatus;
use crate::editor::app::{BuildPlatform, EditorApp};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Número de cards de la fila superior (Windows, Linux, macOS, Android).
const PRIMARY_CARDS: usize = BuildPlatform::PRIMARY.len();
/// Ancho de cada card: 4 cards + 3 gaps + padding de panel llenan el ancho
/// interior (812 px); la fila de 3 consolas se centra debajo con el mismo
/// tamaño de card.
pub const CARD_WIDTH: f32 = 197.0;
/// Alto fijo de card: icono + badge + título + descripción (2 líneas).
pub const CARD_HEIGHT: f32 = 208.0;
/// Separación entre cards: el `item_spacing.x` que `theme::apply` fija (8 px).
const CARD_GAP: f32 = 8.0;
/// Separación vertical entre la fila principal y la de consolas.
const ROW_GAP: f32 = 8.0;
/// Margen interior de `modal_panel` (16 px por lado).
const PANEL_PAD: f32 = 16.0;
/// Alto de la etiqueta centrada de plataforma (`modal_title`, 15 px).
const HEADING_H: f32 = 19.0;
const CAPTION_H: f32 = 15.0;
const BUTTON_H: f32 = 30.0;
/// Ancho del botón «Browse…», en la misma fila que el campo de salida.
const BROWSE_BUTTON_W: f32 = 120.0;
/// Hueco siempre reservado para la nota de host (alto fijo de ventana).
const HOST_NOTE_H: f32 = 24.0;
/// Bloque de preflight Android (título + estado + lista acotada + acción).
const ANDROID_PREFLIGHT_H: f32 = 180.0;
const SEPARATOR_H: f32 = 9.0;
/// Holgura sobre la suma de filas para que ningún footer quede recortado.
const HEIGHT_SLACK: f32 = 12.0;
/// Respiro superior del cluster icono/badge/título dentro de la card
/// (mismo aire que la card «Coming soon» de plugins_modal).
const CARD_TOP_PAD: f32 = 16.0;

/// Ancho total de la fila de consolas (cards + gaps entre ellas).
fn console_row_width() -> f32 {
    let cards = BuildPlatform::CONSOLES.len() as f32;
    cards * CARD_WIDTH + (cards - 1.0) * CARD_GAP
}

/// Ancho interior de la ventana nativa, derivado de la fila superior de cards.
pub const WINDOW_WIDTH: f64 = (2.0 * PANEL_PAD
    + PRIMARY_CARDS as f32 * CARD_WIDTH
    + (PRIMARY_CARDS - 1) as f32 * CARD_GAP) as f64;
/// Alto interior fijo, derivado de las filas del contenido (sin fit dinámico).
pub const WINDOW_HEIGHT: f64 = (2.0 * PANEL_PAD
    + HEADING_H
    + 4.0
    + CARD_HEIGHT
    + ROW_GAP
    + CARD_HEIGHT
    + HOST_NOTE_H
    + 10.0
    + CAPTION_H
    + 4.0
    + BUTTON_H
    + 10.0
    + ANDROID_PREFLIGHT_H
    + 10.0
    + SEPARATOR_H
    + 8.0
    + BUTTON_H
    + HEIGHT_SLACK) as f64;

/// Glifo phosphor de la plataforma. Este set no tiene marca de Linux
/// (`TERMINAL_WINDOW`) ni logotipos de consola: las tres consolas reutilizan
/// el mando genérico (`GAME_CONTROLLER`) y se distinguen por su título.
fn platform_icon(platform: BuildPlatform) -> &'static str {
    match platform {
        BuildPlatform::Windows => icons::WINDOWS_LOGO,
        BuildPlatform::Linux => icons::TERMINAL_WINDOW,
        BuildPlatform::MacOS => icons::APPLE_LOGO,
        BuildPlatform::Android => icons::ANDROID_LOGO,
        BuildPlatform::Xbox | BuildPlatform::PlayStation | BuildPlatform::NintendoSwitch => {
            icons::GAME_CONTROLLER
        }
    }
}

fn platform_description(locale: Locale, platform: BuildPlatform) -> &'static str {
    match platform {
        BuildPlatform::Windows => tr(locale, "Velopack Setup.exe installer"),
        BuildPlatform::Linux => tr(locale, "Velopack package for Linux"),
        BuildPlatform::MacOS => tr(locale, "No toolchain yet"),
        BuildPlatform::Android => tr(locale, "Debug APK (Android SDK/NDK)"),
        BuildPlatform::Xbox | BuildPlatform::PlayStation | BuildPlatform::NintendoSwitch => {
            tr(locale, "No SDK yet")
        }
    }
}

/// Badge de estado de la card: construi­ble aquí, próxima, o solo en su host.
fn badge_text(locale: Locale, platform: BuildPlatform) -> &'static str {
    if platform.available_on_host() {
        tr(locale, "Available")
    } else if platform.is_coming_soon() {
        tr(locale, "Coming soon")
    } else if platform == BuildPlatform::Windows {
        tr(locale, "Windows host only")
    } else {
        tr(locale, "Linux host only")
    }
}

/// Pastilla de estado con los tokens de badge del tema (patrón `badge` de
/// plugins_modal: marco redondeado + etiqueta pequeña).
fn badge(ui: &mut egui::Ui, text: &str, available: bool) {
    let (fill, stroke, color) = if available {
        (
            theme::BADGE_GREEN_BG,
            theme::BADGE_GREEN_BORDER,
            theme::BADGE_GREEN_TEXT,
        )
    } else {
        (egui::Color32::TRANSPARENT, theme::BORDER, theme::TEXT_MUTED)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(color));
        });
}

/// Card de plataforma estilo launcher. Devuelve `true` si estaba habilitada y
/// se pulsó en cualquier parte de la tarjeta. Las deshabilitadas (próximas o
/// del otro host) no aceptan click ni cursor de mano.
fn platform_card(
    ui: &mut egui::Ui,
    locale: Locale,
    platform: BuildPlatform,
    selected: bool,
) -> bool {
    let enabled = platform.available_on_host();
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(CARD_WIDTH, CARD_HEIGHT), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let (fill, stroke, stroke_width) = if selected {
        (theme::INFO.linear_multiply(0.15), theme::ACCENT, 1.5)
    } else if hovered {
        (theme::SIDEBAR_BG, theme::INFO, 1.0)
    } else {
        (theme::SIDEBAR_BG, theme::BORDER, 1.0)
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(stroke_width, stroke))
            .corner_radius(6)
            .inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 8,
                bottom: 12,
            })
            .show(ui, |ui| {
                ui.set_width(CARD_WIDTH - 26.0);
                ui.set_min_height(CARD_HEIGHT - 20.0);
                if !enabled {
                    ui.set_opacity(0.72);
                }
                ui.vertical_centered(|ui| {
                    ui.add_space(CARD_TOP_PAD);
                    ui.label(RichText::new(platform_icon(platform)).size(36.0).color(
                        if !enabled {
                            theme::TEXT_MUTED
                        } else if selected {
                            theme::ACCENT
                        } else {
                            theme::TEXT
                        },
                    ));
                    ui.add_space(8.0);
                    badge(ui, badge_text(locale, platform), enabled);
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(tr(locale, platform.label()))
                            .size(15.0)
                            .strong()
                            .color(if enabled {
                                theme::TEXT
                            } else {
                                theme::TEXT_MUTED
                            }),
                    );
                    ui.add_space(4.0);
                    ui_kit::note(ui, platform_description(locale, platform));
                });
            });
    });
    enabled && response.clicked()
}

/// Explica por qué la plataforma elegida no puede cocinarse desde este host
/// (solo puede aparecer si la selección por defecto cae en ese caso).
fn host_note(locale: Locale, platform: BuildPlatform) -> Option<&'static str> {
    match (platform, BuildPlatform::host_platform()) {
        (BuildPlatform::Windows, Some(BuildPlatform::Linux)) => {
            Some(tr(locale, "Windows builds require a Windows host."))
        }
        (BuildPlatform::Linux, Some(BuildPlatform::Windows)) => {
            Some(tr(locale, "Linux builds require a Linux host."))
        }
        (_, None) if !platform.is_coming_soon() => Some(tr(
            locale,
            "This platform can only be built from its own host.",
        )),
        _ => None,
    }
}

/// Dibuja el cuerpo en la ventana modal externa y aplica la decisión.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if !app.build_modal_open {
        return;
    }
    let locale = app.cli.locale;
    let mut confirm = false;
    let mut browse = false;
    let mut recheck_android = false;

    ui_kit::modal_panel(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui_kit::modal_title(ui, tr(locale, "CHOOSE YOUR PLATFORM"));
        });
        ui.add_space(4.0);
        ui_kit::top_row(ui, |ui| {
            for platform in BuildPlatform::PRIMARY {
                if platform_card(ui, locale, platform, app.build_platform == platform) {
                    app.select_build_platform(platform);
                }
            }
        });
        ui.add_space(ROW_GAP);
        // Fila de consolas: mismas cards, centradas bajo la fila principal.
        // `vertical_centered` centra el rect de ancho exacto de la fila en el
        // ancho interior del modal (el `with_layout` con `Align::Center` no
        // desplaza el cursor inicial de una fila de varios widgets).
        // Están bloqueadas (`available_on_host() == false`): no aceptan click.
        ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(console_row_width(), CARD_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Min),
                |ui| {
                    for platform in BuildPlatform::CONSOLES {
                        if platform_card(ui, locale, platform, app.build_platform == platform) {
                            app.select_build_platform(platform);
                        }
                    }
                },
            );
        });

        // Hueco de nota siempre reservado: el alto de la ventana es fijo.
        ui.vertical(|ui| {
            ui.set_height(HOST_NOTE_H);
            if let Some(note) = host_note(locale, app.build_platform) {
                ui.add_space(6.0);
                ui_kit::note(ui, note);
            }
        });

        ui.add_space(10.0);
        ui_kit::caption(ui, tr(locale, "Output folder"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let field_width = (ui.available_width() - BROWSE_BUTTON_W - spacing).max(0.0);
            ui_kit::text_field_sized_height(
                ui,
                field_width,
                BUTTON_H,
                &mut app.build_out_draft,
                tr(locale, "Output folder"),
            );
            if ui_kit::wide_button_click_sized(
                ui,
                BROWSE_BUTTON_W,
                icons::FOLDER_OPEN,
                tr(locale, "Browse…"),
                "",
                theme::TEXT,
            ) {
                browse = true;
            }
        });

        ui.add_space(10.0);
        ui_kit::caption(ui, tr(locale, "Build requirements"));
        ui.add_space(4.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), ANDROID_PREFLIGHT_H - CAPTION_H - 4.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                if app.build_platform == BuildPlatform::Android {
                    match &app.build_android_preflight {
                        AndroidPreflightStatus::Idle | AndroidPreflightStatus::Checking => {
                            ui_kit::note(ui, tr(locale, "Checking Android build requirements..."));
                        }
                        AndroidPreflightStatus::Error(err) => {
                            ui_kit::note(ui, tr(locale, "Could not verify Android requirements."));
                            ui.add_space(4.0);
                            ui_kit::body_text(ui, err);
                        }
                        AndroidPreflightStatus::Done(report) if report.ok => {
                            ui_kit::note(ui, tr(locale, "All Android requirements are ready."));
                        }
                        AndroidPreflightStatus::Done(report) => {
                            ui_kit::note(
                                ui,
                                tr(
                                    locale,
                                    "Missing requirements for the current host. Install them, then re-check.",
                                ),
                            );
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical()
                                .id_salt("android_preflight_missing")
                                .max_height(96.0)
                                .show(ui, |ui| {
                                    for item in &report.missing {
                                        let line = format!("• {} — {}", item.message, item.install);
                                        ui_kit::body_text(ui, &line);
                                        ui.add_space(4.0);
                                    }
                                });
                        }
                    }
                    ui.add_space(6.0);
                    let can_recheck =
                        !matches!(app.build_android_preflight, AndroidPreflightStatus::Checking);
                    if ui_kit::wide_button_click_sized(
                        ui,
                        140.0,
                        icons::ARROWS_CLOCKWISE,
                        tr(locale, "Re-check"),
                        "",
                        theme::TEXT,
                    ) && can_recheck
                    {
                        recheck_android = true;
                    }
                } else {
                    ui_kit::note(ui, tr(locale, "No extra requirements to check for this platform."));
                }
            },
        );

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        let android_ready = match app.build_platform {
            BuildPlatform::Android => matches!(
                &app.build_android_preflight,
                AndroidPreflightStatus::Done(report) if report.ok
            ),
            _ => true,
        };
        let can_build = app.build_platform.available_on_host()
            && !app.build_out_draft.trim().is_empty()
            && app.can_build()
            && android_ready;
        let width = ui.available_width();
        if ui_kit::modal_button(
            ui,
            icons::PACKAGE,
            tr(locale, "START GAME PACKAGING PROCESS"),
            ModalButtonStyle::Primary,
            width,
            can_build,
        ) {
            confirm = true;
        }
    });

    if browse
        && let Some(path) = rfd::FileDialog::new()
            .set_title(tr(locale, "Output folder"))
            .pick_folder()
    {
        app.build_out_draft = path.to_string_lossy().into_owned();
    }

    if recheck_android {
        app.start_android_preflight_check();
    }

    if confirm {
        app.build_modal_open = false;
        app.begin_build_from_modal();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_both_platform_rows() {
        let interior = WINDOW_WIDTH as f32 - 2.0 * PANEL_PAD;
        let primary_width =
            PRIMARY_CARDS as f32 * CARD_WIDTH + (PRIMARY_CARDS - 1) as f32 * CARD_GAP;
        assert!((primary_width - interior).abs() < 0.01);
        let console_width = console_row_width();
        assert!(
            console_width < interior,
            "la fila de consolas cabe centrada"
        );
        let left = (interior - console_width) * 0.5;
        let right = interior - console_width - left;
        assert!(
            (left - right).abs() < 0.01 && left > 0.0,
            "la fila de consolas debe quedar centrada respecto al ancho interior"
        );
        assert!(WINDOW_HEIGHT > f64::from(2.0 * CARD_HEIGHT + ROW_GAP));
    }
}
