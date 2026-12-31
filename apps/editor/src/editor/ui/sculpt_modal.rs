//! Native window body of the object sculpt tool: brush settings and mode.
//!
//! Picking a mode closes the window and activates the engine-side brush
//! (`set_sculpt_tool`); closing with the window X changes nothing.

use egui_phosphor::regular as icons;
use rai_engine_core::sculpt::{
    SCULPT_DEFAULT_FALLOFF, SCULPT_DEFAULT_RADIUS, SCULPT_DEFAULT_STRENGTH, SculptDetail,
    SculptMode,
};
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Range of the radius slider; the wheel goes further.
const RADIUS_MIN: f32 = 0.05;
const RADIUS_MAX: f32 = 5.0;

/// Brush settings kept between openings of the window.
pub(crate) struct SculptToolState {
    pub(crate) picker_open: bool,
    radius: f32,
    strength: f32,
    falloff: f32,
    detail: SculptDetail,
    symmetry: [bool; 3],
}

impl Default for SculptToolState {
    fn default() -> Self {
        Self {
            picker_open: false,
            radius: SCULPT_DEFAULT_RADIUS,
            strength: SCULPT_DEFAULT_STRENGTH,
            falloff: SCULPT_DEFAULT_FALLOFF,
            detail: SculptDetail::default(),
            symmetry: [false; 3],
        }
    }
}

fn slider(ui: &mut egui::Ui, label: &str, value: &mut f32, min: f32, max: f32) {
    ui_kit::label_value(ui, label, &format!("{value:.2}"));
    ui.add_space(4.0);
    ui_kit::range_slider(ui, value, min, max, 0.05, theme::ACCENT);
    ui.add_space(8.0);
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if !app.left_sidebar.sculpt.picker_open {
        return;
    }
    let locale = app.cli.locale;
    let has_selection = app.selected_entity.is_some();
    let state = &mut app.left_sidebar.sculpt;
    let mut chosen: Option<SculptMode> = None;
    let mut reset = false;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::body_text(
            ui,
            tr(
                locale,
                "Choose a brush and drag on a figure or merged entity.",
            ),
        );
        ui.add_space(10.0);
        slider(
            ui,
            tr(locale, "Radius (m)"),
            &mut state.radius,
            RADIUS_MIN,
            RADIUS_MAX,
        );
        slider(ui, tr(locale, "Strength"), &mut state.strength, 0.05, 1.0);
        slider(ui, tr(locale, "Falloff"), &mut state.falloff, 0.05, 1.0);

        ui_kit::caption(ui, tr(locale, "Detail"));
        ui.add_space(4.0);
        let tiers = SculptDetail::ALL.map(|detail| {
            let label = match detail {
                SculptDetail::Low => tr(locale, "Low"),
                SculptDetail::Medium => tr(locale, "Medium"),
                SculptDetail::High => tr(locale, "High"),
            };
            (label, detail == state.detail)
        });
        if let Some(index) =
            ui_kit::tier_row_choice(ui, &tiers, tr(locale, "Triangles added under the brush"))
        {
            state.detail = SculptDetail::ALL[index];
        }
        ui.add_space(8.0);
        ui_kit::caption(ui, tr(locale, "Symmetry"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (on, label) in state.symmetry.iter_mut().zip(["X", "Y", "Z"]) {
                if ui_kit::pill_button_click(
                    ui,
                    label,
                    *on,
                    tr(locale, "Mirror strokes on this local axis"),
                ) {
                    *on = !*on;
                }
            }
        });
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        let modes = [
            (SculptMode::Push, icons::ARROW_DOWN, tr(locale, "Push")),
            (SculptMode::Pull, icons::ARROW_UP, tr(locale, "Pull")),
            (SculptMode::Smooth, icons::WAVE_SINE, tr(locale, "Smooth")),
            (SculptMode::Flatten, icons::MINUS, tr(locale, "Flatten")),
            (SculptMode::Inflate, icons::CIRCLE, tr(locale, "Inflate")),
            (SculptMode::Pinch, icons::ARROWS_IN, tr(locale, "Pinch")),
        ];
        for row in modes.chunks(2) {
            ui.columns(2, |columns| {
                for (column, &(mode, icon, label)) in columns.iter_mut().zip(row) {
                    let width = column.available_width();
                    if ui_kit::modal_button(
                        column,
                        icon,
                        label,
                        ModalButtonStyle::Primary,
                        width,
                        true,
                    ) {
                        chosen = Some(mode);
                    }
                }
            });
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        let width = ui.available_width();
        reset = ui_kit::modal_button(
            ui,
            icons::ARROW_COUNTER_CLOCKWISE,
            tr(locale, "Reset selected to original shape"),
            ModalButtonStyle::Secondary,
            width,
            has_selection,
        );
    });

    if reset && let Some(id) = app.selected_entity.as_ref().map(|e| e.id) {
        app.send_engine(json!({ "cmd": "reset_sculpt", "id": id }));
        app.left_sidebar.sculpt.picker_open = false;
    }
    let Some(mode) = chosen else {
        return;
    };
    crate::editor::ui::cut_modal::deactivate_cut_tool(app);
    let state = &app.left_sidebar.sculpt;
    let command = json!({
        "cmd": "set_sculpt_tool",
        "mode": mode,
        "radius": state.radius,
        "strength": state.strength,
        "falloff": state.falloff,
        "detail": state.detail,
        "symmetry": state.symmetry,
    });
    app.left_sidebar.active_tool = Some("sculpt_object");
    app.placement_hint = Some(
        tr(
            locale,
            "Left click apply · Right click invert · Wheel resize · Q/E strength · Esc exit",
        )
        .to_string(),
    );
    app.send_engine(command);
    app.push_log(
        format!("[Esculpir] Pincel de objetos activo ({})", mode.key()),
        false,
    );
    app.left_sidebar.sculpt.picker_open = false;
}
