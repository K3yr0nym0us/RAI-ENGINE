//! Native window body for the terraforming brush shape picker.
//!
//! Picking a shape closes the window and activates the engine-side
//! `terraform` tool (`set_active_tool` with tool `terraform`); closing
//! with the window X cancels without activating anything.

use egui_phosphor::regular as icons;
use rai_engine_core::terraform::{TERRAFORM_DEFAULT_SIZE, TerraformShape};
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Draws the shape picker in the external modal window and applies the choice.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if !app.left_sidebar.terraform_picker_open {
        return;
    }
    let locale = app.cli.locale;
    let mut chosen: Option<TerraformShape> = None;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::body_text(ui, tr(locale, "Choose a shape to sculpt the terrain."));
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        let width = ui.available_width();
        let choices = [
            (TerraformShape::Circle, icons::CIRCLE, tr(locale, "Circle")),
            (TerraformShape::Square, icons::SQUARE, tr(locale, "Square")),
            (
                TerraformShape::Triangle,
                icons::TRIANGLE,
                tr(locale, "Triangle"),
            ),
        ];
        for (shape, icon, label) in choices {
            if ui_kit::modal_button(ui, icon, label, ModalButtonStyle::Primary, width, true) {
                chosen = Some(shape);
            }
            ui.add_space(6.0);
        }
    });

    if let Some(shape) = chosen {
        crate::editor::ui::cut_modal::deactivate_cut_tool(app);
        app.left_sidebar.active_tool = Some("terraform");
        app.placement_hint = Some(
            tr(
                locale,
                "Left click raise · Right click lower · Wheel resize · Q/E rotate · Esc exit",
            )
            .to_string(),
        );
        app.send_engine(json!({
            "cmd": "set_active_tool",
            "tool": "terraform",
            "preview_kind": shape.key(),
            "preview_scale": [TERRAFORM_DEFAULT_SIZE, 0.0, 0.0],
        }));
        app.push_log(
            format!(
                "[Terreno] Herramienta de terraformación activa ({})",
                shape.key()
            ),
            false,
        );
        app.left_sidebar.terraform_picker_open = false;
    }
}
