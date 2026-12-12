//! Contenido de la ventana nativa «Build game»: selector de plataforma con
//! cards estilo launcher (icono centrado, badge, título y descripción) y
//! carpeta de salida. Es una ventana nativa independiente (`NativeModal::
//! BuildGame` en modal_window.rs), nunca un overlay sobre el frame principal:
//! al confirmar, el job de cook+instalador corre en segundo plano y el progreso
//! queda en la consola (`app/build.rs`).

use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::{BuildPlatform, EditorApp};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Ancho de cada card de plataforma: 5 cards + 4 gaps + padding de panel
/// (860 px interiores) caben en una fila en pantallas normales; el clamp
/// genérico del 90 % de modal_window protege pantallas pequeñas.
pub const CARD_WIDTH: f32 = 156.0;
/// Alto fijo de card: icono + badge + título + descripción (2 líneas).
pub const CARD_HEIGHT: f32 = 208.0;
/// Separación entre cards: el `item_spacing.x` que `theme::apply` fija (8 px).
const CARD_GAP: f32 = 8.0;
/// Margen interior de `modal_panel` (16 px por lado).
const PANEL_PAD: f32 = 16.0;
const TITLE_H: f32 = 19.0;
const BODY_H: f32 = 36.0;
const CAPTION_H: f32 = 15.0;
const TEXT_FIELD_H: f32 = 26.0;
const BUTTON_H: f32 = 30.0;
/// Hueco siempre reservado para la nota de host (alto fijo de ventana).
const HOST_NOTE_H: f32 = 24.0;
const SEPARATOR_H: f32 = 9.0;
/// Holgura sobre la suma de filas para que ningún footer quede recortado.
const HEIGHT_SLACK: f32 = 12.0;
/// Respiro superior del cluster icono/badge/título dentro de la card
/// (mismo aire que la card «Coming soon» de plugins_modal).
const CARD_TOP_PAD: f32 = 16.0;

/// Ancho interior de la ventana nativa, derivado de las cards.
pub const WINDOW_WIDTH: f64 = (2.0 * PANEL_PAD + 5.0 * CARD_WIDTH + 4.0 * CARD_GAP) as f64;
/// Alto interior fijo, derivado de las filas del contenido (sin fit dinámico).
pub const WINDOW_HEIGHT: f64 = (2.0 * PANEL_PAD
    + TITLE_H
    + 8.0
    + BODY_H
    + 10.0
    + CAPTION_H
    + 4.0
    + CARD_HEIGHT
    + HOST_NOTE_H
    + 10.0
    + CAPTION_H
    + 4.0
    + TEXT_FIELD_H
    + 4.0
    + BUTTON_H
    + 10.0
    + SEPARATOR_H
    + 8.0
    + BUTTON_H
    + HEIGHT_SLACK) as f64;

/// Glifo phosphor de la plataforma. Este set no tiene marca de Linux: se usa
/// el genérico más cercano (`TERMINAL_WINDOW`), declarado en el YAML del build.
fn platform_icon(platform: BuildPlatform) -> &'static str {
    match platform {
        BuildPlatform::Windows => icons::WINDOWS_LOGO,
        BuildPlatform::Linux => icons::TERMINAL_WINDOW,
        BuildPlatform::MacOS => icons::APPLE_LOGO,
        BuildPlatform::Android => icons::ANDROID_LOGO,
        BuildPlatform::Consoles => icons::GAME_CONTROLLER,
    }
}

fn platform_description(locale: Locale, platform: BuildPlatform) -> &'static str {
    match platform {
        BuildPlatform::Windows => tr(locale, "Velopack Setup.exe installer"),
        BuildPlatform::Linux => tr(locale, "Velopack package for Linux"),
        BuildPlatform::MacOS => tr(locale, "No toolchain yet"),
        BuildPlatform::Android => tr(locale, "Not opened yet"),
        BuildPlatform::Consoles => tr(locale, "No SDK yet"),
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
    let mut cancel = false;
    let mut browse = false;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::modal_title(ui, tr(locale, "Build game"));
        ui.add_space(8.0);
        ui_kit::body_text(
            ui,
            tr(
                locale,
                "Generate the game installer from the current project. The project is packed first, then cooked and packaged for the selected platform.",
            ),
        );
        ui.add_space(10.0);

        ui_kit::caption(ui, tr(locale, "Platform"));
        ui.add_space(4.0);
        ui_kit::top_row(ui, |ui| {
            for platform in BuildPlatform::ALL {
                if platform_card(ui, locale, platform, app.build_platform == platform) {
                    app.select_build_platform(platform);
                }
            }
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
        ui_kit::text_field(ui, &mut app.build_out_draft, tr(locale, "Output folder"));
        ui.add_space(4.0);
        let width = ui.available_width();
        if ui_kit::wide_button_click_sized(
            ui,
            width,
            icons::FOLDER_OPEN,
            tr(locale, "Browse…"),
            "",
            theme::TEXT,
        ) {
            browse = true;
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        let can_build = app.build_platform.available_on_host()
            && !app.build_out_draft.trim().is_empty()
            && app.can_build();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Primary primero en right_to_left: queda a la derecha.
                if ui_kit::modal_button(
                    ui,
                    icons::PACKAGE,
                    tr(locale, "Build installer"),
                    ModalButtonStyle::Primary,
                    130.0,
                    can_build,
                ) {
                    confirm = true;
                }
                if ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Cancel"),
                    ModalButtonStyle::Secondary,
                    100.0,
                    true,
                ) {
                    cancel = true;
                }
            });
        });
    });

    if browse
        && let Some(path) = rfd::FileDialog::new()
            .set_title(tr(locale, "Output folder"))
            .pick_folder()
    {
        app.build_out_draft = path.to_string_lossy().into_owned();
    }

    if confirm {
        app.build_modal_open = false;
        app.begin_build_from_modal();
    } else if cancel {
        app.build_modal_open = false;
    }
}
