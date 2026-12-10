//! Contenido de la ventana nativa del script Rhai de una pantalla UI Menu.
//!
//! El layout sigue siendo editable en el editor de UI; este script controla el
//! comportamiento (callbacks `on_ui_start`, `on_ui_click`, `on_ui_close`).

use egui_code_editor::CodeEditor;
use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components as ui_kit;
use super::scene_script_modal::{RAI_THEME, rhai_syntax};
use super::widgets;

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(draft) = app.left_sidebar.ui_screen_script.as_mut() else {
        return;
    };

    let mut save = false;
    let mut insert_example = false;
    let syntax = rhai_syntax();
    let is_element = draft.element_id.is_some();

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            ui_kit::caption(ui, tr(locale, "Menu screen"));
            ui.add_space(2.0);
            ui_kit::body_text(ui, &draft.name);
            ui.add_space(6.0);
            if !is_element {
                ui_kit::caption(ui, tr(locale, "Open key (empty = script only)"));
                ui.add_space(2.0);
                ui_kit::text_field(ui, &mut draft.open_key, tr(locale, "Open key"));
                ui.add_space(8.0);
            }

            let editor_width = ui.available_width();
            let editor_height = (ui.available_height() - 52.0).max(220.0);
            egui::ScrollArea::vertical()
                .id_salt("ui_screen_script_scroll")
                .max_height(editor_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    CodeEditor::default()
                        .id_source("ui_screen_script_editor")
                        .with_rows(20)
                        .with_fontsize(13.0)
                        .with_theme(RAI_THEME)
                        .with_numlines(true)
                        .vscroll(false)
                        .desired_width(editor_width)
                        .show(ui, &mut draft.source, &syntax);
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::modal_button(
                    ui,
                    icons::LIGHTNING,
                    tr(locale, "Insert example"),
                    widgets::ModalButtonStyle::Secondary,
                    140.0,
                    true,
                ) {
                    insert_example = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::FLOPPY_DISK,
                        tr(locale, "Save script"),
                        widgets::ModalButtonStyle::Primary,
                        120.0,
                        true,
                    ) {
                        save = true;
                    }
                });
            });
        });

    if insert_example {
        if draft.element_kind.as_deref() == Some("life_bar") {
            draft.source = "// Life bar script: runs when its life changes.\nfn on_life_change(key, value, max) {\n    engine.log(key);\n}\n".to_string();
        } else if is_element {
            draft.source = "// Button script: click on this element.\nfn on_click() {\n    engine.log(\"button clicked\");\n}\n".to_string();
        } else {
            draft.source = crate::editor::ui_screens::DEMO_SETTINGS_MENU_SCRIPT.to_string();
            draft.open_key = "ESC".to_string();
        }
    }
    if save {
        let scope = draft.scope.clone();
        let id = draft.id.clone();
        let source = draft.source.clone();
        let open_key = draft.open_key.trim().to_uppercase();
        let element_id = draft.element_id;
        if let Some(element_id) = element_id {
            if let Some(element) = app
                .hud_elements
                .items
                .iter_mut()
                .find(|element| element.id == element_id)
            {
                element.script_rhai = source.clone();
            }
            let script_cmd = if draft.element_kind.as_deref() == Some("life_bar") {
                "set_player_ui_life_bar_script"
            } else {
                "set_player_ui_button_script"
            };
            app.send_engine(serde_json::json!({
                "cmd": script_cmd,
                "scope": scope.clone(),
                "screen_id": id.clone(),
                "id": element_id,
                "source": source,
            }));
        } else {
            let screens = if scope == "menu" {
                &mut app.ui_screens.menu
            } else {
                &mut app.ui_screens.player
            };
            if let Some(screen) = screens.iter_mut().find(|screen| screen.id == id) {
                screen.script_rhai = source;
                screen.open_key = open_key;
            }
            if scope == "menu" {
                app.sync_ui_menus();
            } else {
                app.sync_player_ui_screens();
            }
        }
        app.left_sidebar.ui_screen_script = None;
        if element_id.is_some() {
            crate::editor::hud_editor::begin_edit(app, &scope, &id);
        }
        app.push_log("[UI Menu] Script guardado", false);
    }
}
