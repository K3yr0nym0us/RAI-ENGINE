use egui::{RichText, Ui};
use egui_phosphor::regular as icons;

use crate::editor::cli::Locale;
use crate::editor::i18n::{t_ctx, tr};
use crate::editor::theme;
use crate::editor::ui::widgets;

use super::super::WorldAction;
use super::config::{MATERIAL_OPTIONS, WEATHER_OPTIONS};
use super::state::{EmitterRow, ParticlesUiState};

pub(in crate::editor::ui::sidebar_right) fn particles_body(
    ui: &mut Ui,
    state: &mut ParticlesUiState,
    locale: Locale,
    actions: &mut Vec<WorldAction>,
) {
    widgets::caption(ui, tr(locale, "Weather"));
    ui.add_space(2.0);

    // Dropdown del clima (el "dropdown" pedido del sidebar derecho).
    let current = state
        .weather
        .and_then(|wire| WEATHER_OPTIONS.iter().find(|option| option.0 == wire));
    let label = current
        .map(|option| tr(locale, option.2))
        .unwrap_or_else(|| tr(locale, "None"));
    let mut next_weather = state.weather;
    egui::ComboBox::from_id_salt("particles_weather_combo")
        .width(ui.available_width())
        .selected_text(RichText::new(label).size(12.5).color(theme::TEXT))
        .show_ui(ui, |ui| {
            for (wire, _, en) in WEATHER_OPTIONS {
                ui.selectable_value(
                    &mut next_weather,
                    Some(wire),
                    RichText::new(tr(locale, en)).size(12.5),
                );
            }
        });
    if next_weather != state.weather {
        state.weather = next_weather;
        actions.push(WorldAction::SetParticleWeather {
            kind: state.weather,
            intensity: state.weather_intensity,
            fall: state.weather_fall,
            wind: state.weather_wind,
        });
    }

    // Intensidad 1-10: densidad de lluvia/nieve (capacidad+tasa) o espesor de niebla.
    widgets::label_value(
        ui,
        tr(locale, "Intensity"),
        &format!("{:.0}", state.weather_intensity),
    );
    if widgets::range_slider(
        ui,
        &mut state.weather_intensity,
        1.0,
        10.0,
        1.0,
        theme::CONTROL_BLUE,
    ) {
        actions.push(WorldAction::SetParticleWeather {
            kind: state.weather,
            intensity: state.weather_intensity,
            fall: state.weather_fall,
            wind: state.weather_wind,
        });
    }

    // Direcci�n de ca�da + velocidad (lluvia/nieve): el viento empuja la ca�da hacia
    // un lado y el multiplicador acelera la velocidad terminal del preset.
    let falling = state
        .weather
        .is_some_and(|wire| *wire == *"rain" || *wire == *"snow");
    if falling {
        ui.add_space(2.0);
        widgets::label_value(
            ui,
            tr(locale, "Fall direction"),
            match state.weather_wind {
                x if x < -0.05 => tr(locale, "Left"),
                x if x > 0.05 => tr(locale, "Right"),
                _ => tr(locale, "Straight"),
            },
        );
        let mut next_wind = state.weather_wind;
        egui::ComboBox::from_id_salt("particles_wind_combo")
            .width(ui.available_width())
            .selected_text(
                RichText::new(match state.weather_wind {
                    x if x < -0.05 => tr(locale, "Left"),
                    x if x > 0.05 => tr(locale, "Right"),
                    _ => tr(locale, "Straight"),
                })
                .size(12.5)
                .color(theme::TEXT),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut next_wind,
                    0.0,
                    RichText::new(tr(locale, "Straight")).size(12.5),
                );
                ui.selectable_value(
                    &mut next_wind,
                    -4.0,
                    RichText::new(tr(locale, "Left")).size(12.5),
                );
                ui.selectable_value(
                    &mut next_wind,
                    4.0,
                    RichText::new(tr(locale, "Right")).size(12.5),
                );
            });
        if next_wind != state.weather_wind {
            state.weather_wind = next_wind;
            actions.push(WorldAction::SetParticleWeather {
                kind: state.weather,
                intensity: state.weather_intensity,
                fall: state.weather_fall,
                wind: state.weather_wind,
            });
        }

        ui.add_space(2.0);
        widgets::label_value(
            ui,
            tr(locale, "Fall speed"),
            &format!("�{:.1}", state.weather_fall),
        );
        if widgets::range_slider(
            ui,
            &mut state.weather_fall,
            0.5,
            3.0,
            0.1,
            theme::CONTROL_BLUE,
        ) {
            actions.push(WorldAction::SetParticleWeather {
                kind: state.weather,
                intensity: state.weather_intensity,
                fall: state.weather_fall,
                wind: state.weather_wind,
            });
        }
    }

    ui.add_space(4.0);
    widgets::caption(ui, tr(locale, "Scene emitters"));
    ui.add_space(2.0);

    if widgets::wide_button_click_sized(
        ui,
        ui.available_width(),
        icons::PLUS,
        tr(locale, "Add emitter"),
        tr(locale, "Open the emitter editor"),
        theme::OUTLINE_SECONDARY,
    ) {
        state.modal = Some(EmitterRow::new_draft("fire"));
        state.modal_is_new = true;
    }

    ui.add_space(3.0);
    // Nombre-n�mero estable: cada material numera sus emisores por orden de la
    // lista (�Fuego 1�, �Agua 2�.). El id real es interno (bot�n de copiar).
    let mut numbers: std::collections::HashMap<&'static str, u32> = Default::default();
    for row in &mut state.emitters {
        let material_label = MATERIAL_OPTIONS
            .iter()
            .find(|(wire, _, _)| *wire == row.material)
            .map(|option| tr(locale, option.2))
            .unwrap_or(row.material);
        let number = numbers
            .entry(row.material)
            .and_modify(|n| *n += 1)
            .or_insert(1);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(4)
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - 64.0).max(0.0);
                    ui.add_sized(
                        [name_width, 18.0],
                        egui::Label::new(
                            RichText::new(format!("{material_label} {number}"))
                                .size(12.0)
                                .color(theme::TEXT),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if widgets::icon_action(
                            ui,
                            icons::TRASH,
                            18.0,
                            theme::DANGER,
                            t_ctx(locale, "Remove", "emitter"),
                        ) {
                            if row.material == "mass_water" {
                                actions.push(WorldAction::RemoveMassWater(row.id));
                            } else if row.material == "liquid_cube" {
                                actions.push(WorldAction::RemoveWaterSource(row.id));
                            } else {
                                actions.push(WorldAction::RemoveParticleEmitter(row.id));
                            }
                        }
                        if widgets::icon_action(
                            ui,
                            icons::COPY,
                            18.0,
                            theme::INFO,
                            tr(locale, "Copy id"),
                        ) {
                            ui.ctx().copy_text(row.id.to_string());
                        }
                        if widgets::icon_action(
                            ui,
                            icons::PENCIL,
                            18.0,
                            theme::WARNING,
                            tr(locale, "Edit"),
                        ) {
                            let mut draft = row.clone();
                            draft.pin_inapplicable_fields();
                            state.modal = Some(draft);
                            state.modal_is_new = false;
                        }
                    });
                });
            });
    }
    if state.emitters.is_empty() {
        widgets::tiny(ui, tr(locale, "No scene emitters."));
    }
}
