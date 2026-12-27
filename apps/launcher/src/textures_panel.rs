//! Texture download control, top-left of the selector (mirrors the language
//! toggle).

use egui::{Rect, pos2, vec2};
use rai_engine_ui::widgets::{ModalButtonStyle, modal_button};

use crate::i18n::{self, Locale};
use crate::textures::TexturePhase;
use crate::theme;
use crate::ui::UiAction;

/// Stays left of the logo at the minimum window width.
const PANEL_WIDTH: f32 = 270.0;
/// While downloading the row also holds the cancel button.
const CANCEL_WIDTH: f32 = 100.0;
const PANEL_HEIGHT: f32 = 60.0;

pub fn show(
    ui: &mut egui::Ui,
    screen: Rect,
    locale: Locale,
    phase: &TexturePhase,
) -> Option<UiAction> {
    let rect = Rect::from_min_size(
        pos2(
            screen.left() + theme::TOGGLE_RIGHT,
            screen.top() + theme::TOGGLE_TOP,
        ),
        vec2(PANEL_WIDTH + 8.0 + CANCEL_WIDTH, PANEL_HEIGHT),
    );
    let mut action = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| match phase {
        TexturePhase::Installed { now: false } => {}
        TexturePhase::Installed { now: true } => {
            note(ui, i18n::textures_installed(locale), theme::MUTED);
        }
        TexturePhase::Missing { remaining } | TexturePhase::Failed { remaining, .. } => {
            let failed = matches!(phase, TexturePhase::Failed { .. });
            let partial = failed || *remaining < i18n::textures_full_size();
            let label = i18n::textures_button(locale, partial, *remaining);
            let response = ui.scope(|ui| {
                if modal_button(
                    ui,
                    "",
                    &label,
                    ModalButtonStyle::Secondary,
                    PANEL_WIDTH,
                    true,
                ) {
                    action = Some(UiAction::DownloadTextures);
                }
            });
            response
                .response
                .on_hover_text(i18n::textures_tooltip(locale));
            if let TexturePhase::Failed { error, .. } = phase {
                note(ui, i18n::textures_failed(locale), theme::ERROR).on_hover_text(error);
            }
        }
        TexturePhase::Downloading { received, total } => {
            ui.horizontal(|ui| {
                let fraction = *received as f32 / (*total).max(1) as f32;
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_width(PANEL_WIDTH)
                        .text(i18n::textures_progress(locale, *received, *total)),
                );
                if modal_button(
                    ui,
                    "",
                    i18n::cancel(locale),
                    ModalButtonStyle::Secondary,
                    CANCEL_WIDTH,
                    true,
                ) {
                    action = Some(UiAction::CancelTextures);
                }
            });
        }
    });
    action
}

fn note(ui: &mut egui::Ui, text: &str, color: egui::Color32) -> egui::Response {
    ui.label(
        egui::RichText::new(text)
            .size(theme::UPDATE_FONT_SIZE)
            .color(color),
    )
}
