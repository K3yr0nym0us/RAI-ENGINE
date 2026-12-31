//! Native window body of the geometry cut tool: shape, size, rotation and depth.
//!
//! Picking a shape activates the engine-side tool immediately (same toggle
//! selection as the figures picker); clicking the active shape again, Esc or
//! leaving the panel deselects it. Every change sends `set_cut_tool` with the
//! complete configuration.

use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components as ui_kit;

/// Short hint shown over the viewport while active.
pub(crate) const CUT_HINT: &str = "Left click cut · Hold [Q] [E] rotate · Wheel height · Hold [+] [-] size · [Shift] fine · [Esc] exit";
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

    fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shape| shape.key() == key)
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
    /// Vertical ghost offset synced with the engine wheel control.
    pub(crate) height_offset: f32,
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
            height_offset: 0.0,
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

    /// Picks a shape; clicking the active shape again deselects the tool.
    pub(crate) fn pick_shape(&mut self, shape: CutShape) {
        if self.active && self.shape == shape {
            self.active = false;
            return;
        }
        self.select_shape(shape);
        self.active = true;
    }

    pub(crate) fn set_size(&mut self, value: f32) {
        let value = value.max(SIZE_MIN);
        self.width = value;
        self.height = value;
    }

    /// Applies settings reported by the engine (Q/E rotation, wheel height,
    /// keyboard resize) without sending them back.
    pub(crate) fn sync_settings(&mut self, event: &Value) {
        let Some(settings) = event.get("settings") else {
            return;
        };
        if let Some(shape) = settings
            .get("shape")
            .and_then(Value::as_str)
            .and_then(CutShape::parse)
        {
            self.shape = shape;
        }
        if let Some(width) = settings.get("width").and_then(Value::as_f64) {
            self.width = width as f32;
        }
        if let Some(height) = settings.get("height").and_then(Value::as_f64) {
            self.height = height as f32;
        }
        if let Some(rotation) = settings.get("rotation_degrees").and_then(Value::as_f64) {
            self.rotation_degrees = rotation as f32;
        }
        if let Some(height_offset) = settings.get("height_offset").and_then(Value::as_f64) {
            self.height_offset = height_offset as f32;
        }
        if let Some(depth) = settings.get("depth") {
            if depth.is_null() {
                self.through = true;
            } else if let Some(depth) = depth.as_f64() {
                self.through = false;
                self.depth = depth as f32;
            }
        }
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
            "height_offset": self.height_offset,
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
pub(crate) fn activate_cut_state(app: &mut EditorApp, event: Option<&Value>) {
    app.left_sidebar.cut.active = true;
    if let Some(event) = event {
        app.left_sidebar.cut.sync_settings(event);
    }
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

fn shape_card(shape: CutShape, locale: crate::editor::cli::Locale) -> (&'static str, &'static str) {
    match shape {
        CutShape::Circle => (icons::CIRCLE, tr(locale, "Circle")),
        CutShape::Square => (icons::SQUARE, tr(locale, "Square")),
        CutShape::Rectangle => (icons::RECTANGLE, tr(locale, "Rectangle")),
        CutShape::Triangle => (icons::TRIANGLE, tr(locale, "Triangle")),
    }
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if !app.left_sidebar.cut.picker_open {
        return;
    }
    if ui.ctx().input(|input| input.key_pressed(egui::Key::Escape)) && app.left_sidebar.cut.active {
        deactivate_cut_tool(app);
    }
    let locale = app.cli.locale;
    let mut changed = false;
    let mut chosen_shape = None;
    let mut warp_cursor = false;
    {
        let state = &mut app.left_sidebar.cut;
        ui_kit::modal_panel(ui, |ui| {
            ui_kit::caption(ui, tr(locale, "Shape"));
            ui.add_space(4.0);
            let (cols, gap_x) = crate::editor::ui::create_entity_modal::grid_gutters(
                ui.available_width(),
                64.0,
                8.0,
            );
            for row in CutShape::ALL.chunks(cols.max(1)) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap_x;
                    for &shape in row {
                        let (icon, label) = shape_card(shape, locale);
                        let active = state.active && state.shape == shape;
                        if ui_kit::tool_card_click_highlight(
                            ui,
                            icon,
                            "",
                            label,
                            label,
                            theme::ACCENT,
                            active,
                            tr(locale, "Cut tool"),
                        ) {
                            chosen_shape = Some(shape);
                        }
                    }
                });
            }
            if let Some(shape) = chosen_shape {
                let was_active = state.active && state.shape == shape;
                state.pick_shape(shape);
                warp_cursor = state.active && !was_active;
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
        });
    }

    if changed {
        if warp_cursor {
            app.left_sidebar.viewport_cursor_warp = true;
        }
        let command = app.left_sidebar.cut.command();
        let active = app.left_sidebar.cut.active;
        app.send_engine(command);
        if active {
            activate_cut_state(app, None);
        } else {
            clear_cut_state(app);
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
        assert_eq!(command["height_offset"], 0.0);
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
    fn picking_a_shape_activates_and_clicking_it_again_deselects() {
        let mut state = CutToolState::default();
        state.pick_shape(CutShape::Rectangle);
        assert!(state.active);
        assert_eq!(state.shape, CutShape::Rectangle);
        state.height = 0.5;
        state.pick_shape(CutShape::Rectangle);
        assert!(!state.active);
        assert_eq!(state.shape, CutShape::Rectangle);
        state.pick_shape(CutShape::Square);
        assert!(state.active);
        assert_eq!(state.shape, CutShape::Square);
        assert_eq!(state.height, state.width);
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
        let mut state = CutToolState {
            active: true,
            through: false,
            depth: 1.25,
            rotation_degrees: 45.0,
            ..CutToolState::default()
        };
        let command = state.command();
        assert_eq!(command["active"], true);
        assert_eq!(command["depth"], 1.25);
        assert_eq!(command["rotation_degrees"], 45.0);

        state.through = true;
        state.depth = 0.0;
        let command = state.command();
        assert!(command["depth"].is_null());
    }

    #[test]
    fn engine_settings_sync_rotation_size_depth_and_height() {
        let mut state = CutToolState::default();
        state.sync_settings(&json!({
            "event": "cut_tool_changed",
            "active": true,
            "settings": {
                "shape": "triangle",
                "width": 2.5,
                "height": 1.25,
                "depth": 0.75,
                "rotation_degrees": -35.0,
                "height_offset": 0.4
            }
        }));
        assert_eq!(state.shape, CutShape::Triangle);
        assert_eq!(state.width, 2.5);
        assert_eq!(state.height, 1.25);
        assert!(!state.through);
        assert_eq!(state.depth, 0.75);
        assert_eq!(state.rotation_degrees, -35.0);
        assert_eq!(state.height_offset, 0.4);
        let command = state.command();
        assert_eq!(command["shape"], "triangle");
        assert_eq!(command["depth"], 0.75);
        assert_eq!(command["height_offset"], f64::from(0.4_f32));

        state.sync_settings(&json!({
            "event": "cut_tool_changed",
            "active": true,
            "settings": {
                "shape": "circle",
                "width": 1.0,
                "height": 1.0,
                "depth": null,
                "rotation_degrees": 90.0,
                "height_offset": 0.0
            }
        }));
        assert_eq!(state.shape, CutShape::Circle);
        assert!(state.through);
        assert_eq!(state.rotation_degrees, 90.0);
    }
}
