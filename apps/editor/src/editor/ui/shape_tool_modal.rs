use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::i18n::tr;
use crate::editor::ui::components as ui_kit;
use crate::editor::ui::create_entity_modal;

struct ShapeCard {
    kind: &'static str,
    icon: &'static str,
    top: &'static str,
    bottom: &'static str,
    label: &'static str,
}

const SHAPE_CARDS: [ShapeCard; 14] = [
    ShapeCard {
        kind: "cube",
        icon: icons::CUBE,
        top: "",
        bottom: "Cube",
        label: "Cube",
    },
    ShapeCard {
        kind: "cylinder",
        icon: icons::CYLINDER,
        top: "",
        bottom: "Cylinder",
        label: "Cylinder",
    },
    ShapeCard {
        kind: "sphere",
        icon: icons::GLOBE,
        top: "",
        bottom: "Sphere",
        label: "Sphere",
    },
    ShapeCard {
        kind: "ramp",
        icon: icons::ANGLE,
        top: "",
        bottom: "Ramp",
        label: "Ramp",
    },
    ShapeCard {
        kind: "stairs",
        icon: icons::STAIRS,
        top: "",
        bottom: "Stairs",
        label: "Stairs",
    },
    ShapeCard {
        kind: "cone",
        icon: icons::TRAFFIC_CONE,
        top: "",
        bottom: "Cone",
        label: "Cone",
    },
    ShapeCard {
        kind: "pyramid",
        icon: icons::TRIANGLE,
        top: "",
        bottom: "Pyramid",
        label: "Pyramid",
    },
    ShapeCard {
        kind: "triangular_prism",
        icon: icons::POLYGON,
        top: "Prism",
        bottom: "Triangular",
        label: "Triangular prism",
    },
    ShapeCard {
        kind: "hexagonal_prism",
        icon: icons::HEXAGON,
        top: "Prism",
        bottom: "Hexagonal",
        label: "Hexagonal prism",
    },
    ShapeCard {
        kind: "capsule",
        icon: icons::PILL,
        top: "",
        bottom: "Capsule",
        label: "Capsule",
    },
    ShapeCard {
        kind: "hemisphere",
        icon: icons::CIRCLE_HALF,
        top: "",
        bottom: "Hemisphere",
        label: "Hemisphere",
    },
    ShapeCard {
        kind: "torus",
        icon: icons::LIFEBUOY,
        top: "",
        bottom: "Torus",
        label: "Torus",
    },
    ShapeCard {
        kind: "tube",
        icon: icons::PIPE,
        top: "",
        bottom: "Tube",
        label: "Tube",
    },
    ShapeCard {
        kind: "arch",
        icon: icons::BRIDGE,
        top: "",
        bottom: "Arch",
        label: "Arch",
    },
];

const PLACEMENT_CONTROLS: &str =
    "[Click] place · Hold [Q] [E] rotate · Hold [Shift] grid · [Esc] back";

/// Fixed footprint of `tool_card`.
const CARD_SIZE: f32 = 64.0;
/// Gutter around and between the cards, both axes.
const GUTTER: f32 = 8.0;
const MAX_COLUMNS: usize = 3;
const ROWS: usize = SHAPE_CARDS.len().div_ceil(MAX_COLUMNS);

/// Narrow vertical window: `MAX_COLUMNS` cards plus their gutters.
pub(crate) const WINDOW_WIDTH: f64 =
    (MAX_COLUMNS as f32 * CARD_SIZE + (MAX_COLUMNS + 1) as f32 * GUTTER) as f64;
/// Height that shows every row without scrolling.
pub(crate) const WINDOW_HEIGHT: f64 = (ROWS as f32 * CARD_SIZE + (ROWS + 1) as f32 * GUTTER) as f64;

/// Native figure-picker window: grid of figure cards only.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut crate::editor::app::EditorApp) {
    if !app.left_sidebar.shapes_window_open {
        return;
    }
    let locale = app.cli.locale;
    let hint = tr(locale, PLACEMENT_CONTROLS);

    let mut selected: Option<(&ShapeCard, &str)> = None;
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(crate::editor::theme::PANEL_BG))
        .show(ui, |ui| {
            // Only scrolls when the editor or the screen is too short.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (cols, gap_x) =
                        create_entity_modal::grid_gutters(ui.available_width(), CARD_SIZE, GUTTER);
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: gap_x as i8,
                            right: gap_x as i8,
                            top: GUTTER as i8,
                            bottom: GUTTER as i8,
                        })
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(gap_x, GUTTER);
                            for row in SHAPE_CARDS.chunks(cols.min(MAX_COLUMNS)) {
                                ui.horizontal(|ui| {
                                    for card in row {
                                        let active =
                                            app.left_sidebar.box_shape_tool.shape.as_deref()
                                                == Some(card.kind);
                                        let top = if card.top.is_empty() {
                                            ""
                                        } else {
                                            tr(locale, card.top)
                                        };
                                        let bottom = tr(locale, card.bottom);
                                        let label = tr(locale, card.label);
                                        if ui_kit::tool_card_click_highlight(
                                            ui,
                                            card.icon,
                                            top,
                                            bottom,
                                            label,
                                            crate::editor::theme::ACCENT,
                                            active,
                                            hint,
                                        ) {
                                            selected = Some((card, label));
                                        }
                                    }
                                });
                            }
                        });
                });
        });

    if let Some((card, label)) = selected {
        app.left_sidebar.box_shape_tool.shape = Some(card.kind.to_string());
        // Placed figures are named after their kind in the editor language.
        app.left_sidebar.box_shape_tool.name = label.to_string();
        crate::editor::ui::sidebar_left::actions::apply_action(
            app,
            crate::editor::ui::sidebar_left::actions::LeftAction::SetActiveTool("place_box_shape"),
        );
        app.left_sidebar.figure_placing = true;
        app.left_sidebar.viewport_cursor_warp = true;
        app.placement_hint = Some(tr(locale, PLACEMENT_CONTROLS).to_string());
    }

    let escape = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
    if escape {
        close_shapes_window(app);
    }
}

/// The figure was placed or dropped: show the picker again.
pub(crate) fn finish_placement(app: &mut crate::editor::app::EditorApp) {
    app.left_sidebar.figure_placing = false;
    app.left_sidebar.box_shape_tool.shape = None;
    app.left_sidebar.active_tool = None;
    app.placement_hint = None;
}

/// Closes the figures window and ends placement.
pub(crate) fn close_shapes_window(app: &mut crate::editor::app::EditorApp) {
    app.left_sidebar.shapes_window_open = false;
    app.left_sidebar.figure_placing = false;
    app.left_sidebar.box_shape_tool.shape = None;
    app.left_sidebar.active_tool = None;
    app.placement_hint = None;
    app.send_engine(json!({ "cmd": "set_active_tool", "tool": "" }));
}
