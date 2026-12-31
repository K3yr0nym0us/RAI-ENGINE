//! Native window body of the geometry cut tool: shape, size, rotation and depth.
//!
//! Every change sends `set_cut_tool` with the complete configuration, including
//! whether the tool is active. Closing the window keeps the current tool state.

use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Short hint shown both in the window and over the viewport while active.
pub(crate) const CUT_HINT: &str = "Click on a surface to cut, Esc to exit";
/// Identifier of the cut tool in `active_tool`.
pub(crate) const CUT_TOOL_ID: &str = "cut_tool";

const SIZE_MIN: f32 = 0.05;
const SIZE_MAX: f32 = 10.0;
const SIZE_STEP: f32 = 0.05;
const DEPTH_MIN: f32 = 0.05;
const DEPTH_MAX: f32 = 10.0;
const DEPTH_STEP: f32 = 0.05;
const ROTATION_MIN: f32 = -180.0;
const ROTATION_MAX: f32 = 180.0;
const ROTATION_STEP: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CutShape {
    Circle,
    Square,
    Rectangle,
    Triangle,
}

impl CutShape {
    pub(crate) const ALL: [Self; 4] = [Self::Circle, Self::Square, Self::Rectangle, Self::Triangle];

    /// Key used by the `set_cut_tool` command.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Rectangle => "rectangle",
            Self::Triangle => "triangle",
        }
    }

    /// Circle and square expose a single size; the others width and height.
    pub(crate) const fn uses_single_size(self) -> bool {
        matches!(self, Self::Circle | Self::Square)
    }
}

/// Cut tool configuration kept between openings of the window.
#[derive(Debug, Clone)]
pub(crate) struct CutToolState {
    pub(crate) picker_open: bool,
    pub(crate) active: bool,
    pub(crate) shape: CutShape,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) rotation_degrees: f32,
    /// `true` cuts through the whole object; `false` uses `depth`.
    pub(crate) through: bool,
    pub(crate) depth: f32,
}

impl Default for CutToolState {
    fn default() -> Self {
        Self {
            picker_open: false,
            active: false,
            shape: CutShape::Circle,
            width: 1.0,
            height: 1.0,
            rotation_degrees: 0.0,
            through: true,
            depth: 1.0,
        }
    }
}

impl CutToolState {
    pub(crate) fn select_shape(&mut self, shape: CutShape) {
        self.shape = shape;
        if shape.uses_single_size() {
            self.height = self.width;
        }
    }

    pub(crate) fn set_size(&mut self, value: f32) {
        let value = value.max(SIZE_MIN);
        self.width = value;
        self.height = value;
    }

    /// Complete `set_cut_tool` command for the current configuration.
    pub(crate) fn command(&self) -> Value {
        let (width, height) = if self.shape.uses_single_size() {
            let size = self.width.max(SIZE_MIN);
            (size, size)
        } else {
            (self.width.max(SIZE_MIN), self.height.max(SIZE_MIN))
        };
        let depth = (!self.through).then(|| self.depth.max(DEPTH_MIN));
        json!({
            "cmd": "set_cut_tool",
            "active": self.active,
            "shape": self.shape.key(),
            "width": width,
            "height": height,
            "depth": depth,
            "rotation_degrees": self.rotation_degrees,
        })
    }
}

/// Clears the editor-side active state without sending a command (the engine
/// already left the tool, e.g. Esc, play started or the scene was reset).
pub(crate) fn clear_cut_state(app: &mut EditorApp) {
    app.left_sidebar.cut.active = false;
    if app.left_sidebar.active_tool == Some(CUT_TOOL_ID) {
        app.left_sidebar.active_tool = None;
        app.placement_hint = None;
    }
}

/// Marks the cut tool active in the editor and shows its viewport hint.
pub(crate) fn activate_cut_state(app: &mut EditorApp) {
    app.left_sidebar.cut.active = true;
    app.left_sidebar.active_tool = Some(CUT_TOOL_ID);
    app.placement_hint = Some(tr(app.cli.locale, CUT_HINT).to_string());
}

/// Deactivates the cut tool because another tool or play took over.
pub(crate) fn deactivate_cut_tool(app: &mut EditorApp) {
    let was_active =
        app.left_sidebar.cut.active || app.left_sidebar.active_tool == Some(CUT_TOOL_ID);
    clear_cut_state(app);
    if was_active {
        let command = app.left_sidebar.cut.command();
        app.send_engine(command);
    }
}

fn slider(ui: &mut egui::Ui, label: &str, value: &mut f32, min: f32, max: f32, step: f32) -> bool {
    ui_kit::label_value(ui, label, &format!("{value:.2}"));
    ui.add_space(4.0);
    let changed = ui_kit::range_slider(ui, value, min, max, step, theme::ACCENT);
    ui.add_space(8.0);
    changed
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if !app.left_sidebar.cut.picker_open {
        return;
    }
    let locale = app.cli.locale;
    let mut changed = false;
    let mut toggle_active = false;
    let mut chosen_shape = None;
    {
        let state = &mut app.left_sidebar.cut;
        ui_kit::modal_panel(ui, |ui| {
            ui_kit::caption(ui, tr(locale, "Shape"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for shape in CutShape::ALL {
                    let (icon, label) = match shape {
                        CutShape::Circle => (icons::CIRCLE, tr(locale, "Circle")),
                        CutShape::Square => (icons::SQUARE, tr(locale, "Square")),
                        CutShape::Rectangle => (icons::RECTANGLE, tr(locale, "Rectangle")),
                        CutShape::Triangle => (icons::TRIANGLE, tr(locale, "Triangle")),
                    };
                    let mut selected = state.shape == shape;
                    if ui_kit::icon_toggle_value(ui, icon, &mut selected, label)
                        && state.shape != shape
                    {
                        chosen_shape = Some(shape);
                    }
                }
            });
            if let Some(shape) = chosen_shape {
                state.select_shape(shape);
                changed = true;
            }
            ui.add_space(8.0);

            if state.shape.uses_single_size() {
                if slider(
                    ui,
                    tr(locale, "Size"),
                    &mut state.width,
                    SIZE_MIN,
                    SIZE_MAX,
                    SIZE_STEP,
                ) {
                    state.set_size(state.width);
                    changed = true;
                }
            } else {
                changed |= slider(
                    ui,
                    tr(locale, "Width"),
                    &mut state.width,
                    SIZE_MIN,
                    SIZE_MAX,
                    SIZE_STEP,
                );
                changed |= slider(
                    ui,
                    tr(locale, "Height"),
                    &mut state.height,
                    SIZE_MIN,
                    SIZE_MAX,
                    SIZE_STEP,
                );
            }
            changed |= slider(
                ui,
                tr(locale, "Rotation (degrees)"),
                &mut state.rotation_degrees,
                ROTATION_MIN,
                ROTATION_MAX,
                ROTATION_STEP,
            );

            ui_kit::caption(ui, tr(locale, "Depth"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui_kit::switch_value(ui, &mut state.through, "") {
                    changed = true;
                }
                ui_kit::body_text(ui, tr(locale, "Cut through"));
            });
            ui.add_space(8.0);
            if !state.through
                && slider(
                    ui,
                    tr(locale, "Depth (m)"),
                    &mut state.depth,
                    DEPTH_MIN,
                    DEPTH_MAX,
                    DEPTH_STEP,
                )
            {
                changed = true;
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            let (icon, label, style) = if state.active {
                (
                    icons::STOP,
                    tr(locale, "Deactivate cut tool"),
                    ModalButtonStyle::Secondary,
                )
            } else {
                (
                    icons::SCISSORS,
                    tr(locale, "Activate cut tool"),
                    ModalButtonStyle::Primary,
                )
            };
            let width = ui.available_width();
            if ui_kit::modal_button(ui, icon, label, style, width, true) {
                toggle_active = true;
            }
            ui.add_space(8.0);
            ui_kit::hint(ui, tr(locale, CUT_HINT));
        });
        if toggle_active {
            state.active = !state.active;
            changed = true;
        }
    }

    if changed {
        let command = app.left_sidebar.cut.command();
        let active = app.left_sidebar.cut.active;
        app.send_engine(command);
        if active {
            activate_cut_state(app);
        } else if app.left_sidebar.active_tool == Some(CUT_TOOL_ID) {
            app.left_sidebar.active_tool = None;
            app.placement_hint = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_is_circle_through_and_inactive() {
        let state = CutToolState::default();
        assert!(!state.active);
        assert_eq!(state.shape, CutShape::Circle);
        assert!(state.through);
        let command = state.command();
        assert_eq!(command["cmd"], "set_cut_tool");
        assert_eq!(command["active"], false);
        assert_eq!(command["shape"], "circle");
        assert_eq!(command["width"], 1.0);
        assert_eq!(command["height"], 1.0);
        assert!(command["depth"].is_null());
        assert_eq!(command["rotation_degrees"], 0.0);
    }

    #[test]
    fn shape_keys_match_the_engine_contract() {
        let keys: Vec<&str> = CutShape::ALL.iter().map(|shape| shape.key()).collect();
        assert_eq!(keys, ["circle", "square", "rectangle", "triangle"]);
        assert!(CutShape::Circle.uses_single_size());
        assert!(CutShape::Square.uses_single_size());
        assert!(!CutShape::Rectangle.uses_single_size());
        assert!(!CutShape::Triangle.uses_single_size());
    }

    #[test]
    fn uniform_shapes_send_the_same_width_and_height() {
        let mut state = CutToolState::default();
        state.select_shape(CutShape::Square);
        state.width = 2.5;
        let command = state.command();
        assert_eq!(command["shape"], "square");
        assert_eq!(command["width"], 2.5);
        assert_eq!(command["height"], 2.5);

        state.set_size(3.0);
        let command = state.command();
        assert_eq!(command["width"], 3.0);
        assert_eq!(command["height"], 3.0);
    }

    #[test]
    fn rectangle_and_triangle_keep_width_and_height_separate() {
        let mut state = CutToolState::default();
        state.select_shape(CutShape::Rectangle);
        state.width = 2.0;
        state.height = 0.5;
        let command = state.command();
        assert_eq!(command["shape"], "rectangle");
        assert_eq!(command["width"], 2.0);
        assert_eq!(command["height"], 0.5);

        state.select_shape(CutShape::Triangle);
        state.height = 1.5;
        let command = state.command();
        assert_eq!(command["shape"], "triangle");
        assert_eq!(command["width"], 2.0);
        assert_eq!(command["height"], 1.5);

        // Returning to a single-size shape keeps the width as the size.
        state.select_shape(CutShape::Circle);
        assert_eq!(state.height, state.width);
        let command = state.command();
        assert_eq!(command["width"], 2.0);
        assert_eq!(command["height"], 2.0);
    }

    #[test]
    fn fixed_depth_and_rotation_follow_the_state() {
        let mut state = CutToolState::default();
        state.active = true;
        state.through = false;
        state.depth = 1.25;
        state.rotation_degrees = 45.0;
        let command = state.command();
        assert_eq!(command["active"], true);
        assert_eq!(command["depth"], 1.25);
        assert_eq!(command["rotation_degrees"], 45.0);

        state.through = true;
        state.depth = 0.0;
        let command = state.command();
        assert!(command["depth"].is_null());
    }
}
