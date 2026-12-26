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

/// Native figure-picker window: grid of figure cards only.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut crate::editor::app::EditorApp) {
    if !app.left_sidebar.shapes_window_open {
        return;
    }
    let locale = app.cli.locale;
    let hint = tr(locale, "Click the scene to place. Q/E rotate, Esc exits");

    let mut selected: Option<(&ShapeCard, &str)> = None;
    ui_kit::modal_panel(ui, |ui| {
        let (cols, gap_x) = create_entity_modal::grid_gutters(ui.available_width(), 64.0, 4.0);
        let margin_x = gap_x as i8;
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: margin_x,
                right: margin_x,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                for row in SHAPE_CARDS.chunks(cols.max(1)) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap_x;
                        for card in row {
                            let active =
                                app.left_sidebar.box_shape_tool.shape.as_deref() == Some(card.kind);
                            let top = if card.top.is_empty() {
                                ""
                            } else {
                                tr(locale, card.top)
                            };
                            let bottom = tr(locale, card.bottom);
                            let label = tr(locale, card.label);
                            if ui_kit::tool_card_click(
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
                    ui.add_space(4.0);
                }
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
    }

    let escape = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
    if escape {
        close_shapes_window(app);
    }
}

/// Closes the figures window and ends placement.
pub(crate) fn close_shapes_window(app: &mut crate::editor::app::EditorApp) {
    app.left_sidebar.shapes_window_open = false;
    app.left_sidebar.box_shape_tool.shape = None;
    app.left_sidebar.active_tool = None;
    app.placement_hint = None;
    app.send_engine(json!({ "cmd": "set_active_tool", "tool": "" }));
}
