//! Selector de plataforma para el build final del juego (modal overlay).
//!
//! Solo Windows y Linux pueden construirse, y solo desde su propio host;
//! macOS, Android y consolas se listan deshabilitadas («Coming soon»):
//! jamás una opción que genere algo falso. Al confirmar, el proyecto actual
//! se empaqueta a un temporal y el job de cook+instalador corre en segundo
//! plano dejando las líneas en la consola.

use egui_phosphor::regular as icons;

use crate::editor::app::{BuildPlatform, EditorApp};
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

const MODAL_WIDTH: f32 = 430.0;

/// Explica por qué la plataforma elegida no puede cocinarse desde este host.
fn host_note(locale: crate::editor::cli::Locale, platform: BuildPlatform) -> Option<&'static str> {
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

/// Dibuja la modal si el botón Build la abrió. Debe llamarse después de los
/// paneles para que el backdrop cubra toda la ventana (como las demás overlay).
pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    if !app.build_modal_open {
        return;
    }
    let locale = app.cli.locale;
    let mut confirm = false;
    let mut cancel = false;
    let mut browse = false;

    let modal = egui::Modal::new(egui::Id::new("editor_build_game_modal"))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::SIDEBAR_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(MODAL_WIDTH);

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
            for platform in BuildPlatform::ALL {
                ui.horizontal(|ui| {
                    if platform.is_coming_soon() {
                        // Sin toolchain: nombre atenuado, nunca una opción falsa.
                        ui_kit::caption(ui, platform.label());
                        ui_kit::note(ui, tr(locale, "Coming soon"));
                    } else if ui_kit::pill_button_click(
                        ui,
                        platform.label(),
                        app.build_platform == platform,
                        "",
                    ) {
                        app.build_platform = platform;
                    }
                });
                ui.add_space(2.0);
            }
            if let Some(note) = host_note(locale, app.build_platform) {
                ui.add_space(6.0);
                ui_kit::note(ui, note);
            }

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

    // Clic fuera de la modal o Esc.
    if modal.should_close() {
        cancel = true;
    }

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
