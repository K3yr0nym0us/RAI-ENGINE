use egui::{Align, Layout};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::hud_editor::{self, HudElement, HudElementKind, HudNested};
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::super::components as ui_kit;

/// Botón de la zona única de alta: ejecuta el alta de siempre (payload y
/// pendiente) en `on_add`, SIN cerrar la modal grande: con la grilla
/// visible la grande solo se cierra por su X (o al salir de la edición).
pub(super) fn creation_button(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    label: &str,
    on_add: fn(&mut EditorApp),
    width: f32,
) {
    if ui_kit::modal_button(
        ui,
        icons::PLUS,
        label,
        ui_kit::ModalButtonStyle::Primary,
        width,
        true,
    ) {
        on_add(app);
    }
}

pub(super) fn add_text(app: &mut EditorApp) {
    // El alta nace con la fuente por defecto del motor, sin abrir selector.
    // La modal grande PERMANECE abierta (se pueden insertar varios seguidos);
    // al resolverse el pendiente, la mini nativa abre conviviendo con ella.
    hud_editor::add_from_asset(app, true, "");
    mark_pending_creation(app, HudElementKind::Text);
}

pub(super) fn add_button(app: &mut EditorApp) {
    let locale = app.cli.locale;
    app.send_engine(json!({
        "cmd": "add_player_ui_button",
        "type": "rect",
        "round": 4.0,
        "backgroundColor": "#171a24",
        "transparencyBackground": 94.0,
        "text": tr(locale, "Button").to_string(),
        "textColor": "#f5f7ff",
        "transparencyText": 100.0,
        "fontPath": "",
        "fontName": "",
        "borderColor": "#4085eb",
        "borderWeight": 1.4,
    }));
    mark_pending_creation(app, HudElementKind::Button);
}

/// Guarda el techo de id del tipo CREADO (lista motor actual): la resolución
/// solo acepta un id mayor que el techo, para no abrir la mini-modal del
/// elemento anterior mientras la lista aún no incluye el nuevo.
pub(super) fn mark_pending_creation(app: &mut EditorApp, kind: HudElementKind) {
    let ceiling = app
        .hud_elements
        .items
        .iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.id)
        .max();
    app.hud_editor.pending_creation = Some((kind, ceiling));
}

pub(super) fn add_text_input(app: &mut EditorApp) {
    app.send_engine(json!({
        "cmd": "add_player_ui_text_input",
        "font_path": "",
    }));
    mark_pending_creation(app, HudElementKind::TextInput);
}

pub(super) fn add_range(app: &mut EditorApp) {
    app.send_engine(json!({ "cmd": "add_player_ui_range" }));
    mark_pending_creation(app, HudElementKind::Range);
}

pub(super) fn add_select(app: &mut EditorApp) {
    app.send_engine(json!({ "cmd": "add_player_ui_select" }));
    mark_pending_creation(app, HudElementKind::Select);
}

pub(super) fn add_radio(app: &mut EditorApp) {
    app.send_engine(json!({ "cmd": "add_player_ui_radio_group" }));
    mark_pending_creation(app, HudElementKind::Radio);
}

pub(super) fn add_image(app: &mut EditorApp) {
    app.hud_editor.image_draft = app
        .assets
        .hud_images
        .first()
        .map(|image| image.path.clone())
        .unwrap_or_default();
    // El selector de imagen se abre DESDE la grande (anidado en su ctx, como
    // antes del flujo de alta): la grande permanece abierta; al confirmar,
    // el alta marca el pendiente en `asset_selector` y la mini convive.
    app.hud_editor.nested = Some(HudNested::AddImage);
}

pub(super) fn add_object(app: &mut EditorApp) {
    if app.hud_editor.object_draw_active {
        // «Cancel drawing» (solo alcanzable si la modal se reabrió a mitad
        // del dibujo): apaga la herramienta sin cerrar la modal grande.
        if app.hud_editor.pending_creation.map(|(kind, _)| kind) == Some(HudElementKind::Object) {
            app.hud_editor.pending_creation = None;
        }
        hud_editor::toggle_draw(app, false);
        return;
    }
    // Dibujo por puntas en el viewport con la grande abierta (movible: el
    // usuario clica las zonas no tapadas); la mini abre al completarse el
    // polígono (la lista trae entonces el nuevo id), no al activar.
    mark_pending_creation(app, HudElementKind::Object);
    hud_editor::toggle_draw(app, true);
}

pub(super) fn asset_options(app: &EditorApp, is_font: bool) -> Vec<(String, String)> {
    if is_font {
        app.assets
            .fonts
            .iter()
            .map(|entry| (entry.path.clone(), entry.name.clone()))
            .collect()
    } else {
        app.assets
            .hud_images
            .iter()
            .map(|entry| (entry.path.clone(), entry.name.clone()))
            .collect()
    }
}

fn dialog_actions<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) {
    ui.with_layout(Layout::right_to_left(Align::Center), add_contents);
}

pub(super) fn asset_selector(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    is_font: bool,
    for_element: Option<(HudElementKind, u32)>,
) {
    let locale = app.cli.locale;
    let mut options = asset_options(app, is_font);
    if is_font {
        // «Default font» es una opción válida (ruta vacía = fuente del
        // motor), seleccionable y preseleccionada al cambiar de fuente.
        options.insert(0, (String::new(), tr(locale, "Default font").to_string()));
    }
    let field = if is_font {
        &mut app.hud_editor.font_draft
    } else {
        &mut app.hud_editor.image_draft
    };
    let mut selected = if is_font {
        Some(field.clone())
    } else {
        (!field.is_empty()).then(|| field.clone())
    };
    let width = ui.available_width();
    if ui_kit::combo_string(
        ui,
        if is_font {
            "hud_font_combo"
        } else {
            "hud_image_combo"
        },
        width,
        &options,
        &mut selected,
    ) {
        *field = selected.clone().unwrap_or_default();
    }
    if options.is_empty() || (is_font && options.len() == 1) {
        ui_kit::hint(ui, tr(locale, "No assets available."));
    }
    let has_selection = is_font || !field.is_empty();
    ui.add_space(10.0);
    dialog_actions(ui, |ui| {
        if ui_kit::modal_button(
            ui,
            icons::CHECK,
            tr(locale, "Add"),
            ui_kit::ModalButtonStyle::Primary,
            100.0,
            has_selection,
        ) {
            let path = if is_font {
                app.hud_editor.font_draft.clone()
            } else {
                app.hud_editor.image_draft.clone()
            };
            if let Some((kind, id)) = for_element {
                if let Some(element) = app
                    .hud_elements
                    .items
                    .iter()
                    .find(|element| element.kind == kind && element.id == id)
                    .cloned()
                {
                    hud_editor::set_props(app, &element, json!({ "font_path": path }));
                }
                app.hud_editor.nested = None;
            } else {
                // Alta de imagen desde la ventana principal (modal grande ya
                // cerrada por `add_image`): marca el pendiente para que la
                // mini-modal abra al llegar la lista. El alta de texto desde
                // el sidebar (`SelectFont`, modal grande abierta) no marca.
                if !is_font && !app.hud_editor.open {
                    mark_pending_creation(app, HudElementKind::Image);
                }
                hud_editor::add_from_asset(app, is_font, &path);
            }
        }
        if ui_kit::modal_button(
            ui,
            icons::X,
            tr(locale, "Cancel"),
            ui_kit::ModalButtonStyle::Secondary,
            100.0,
            true,
        ) {
            app.hud_editor.nested = None;
        }
    });
}

pub(super) fn texture_selector(ui: &mut egui::Ui, app: &mut EditorApp, element_id: u32) {
    let locale = app.cli.locale;
    let options = asset_options(app, false);
    let mut selected =
        (!app.hud_editor.image_draft.is_empty()).then(|| app.hud_editor.image_draft.clone());
    let width = ui.available_width();
    if ui_kit::combo_string(ui, "hud_texture_combo", width, &options, &mut selected) {
        app.hud_editor.image_draft = selected.clone().unwrap_or_default();
    }
    if options.is_empty() {
        ui_kit::hint(ui, tr(locale, "No images available."));
    }
    ui.add_space(10.0);
    dialog_actions(ui, |ui| {
        if ui_kit::modal_button(
            ui,
            icons::CHECK,
            tr(locale, "Assign"),
            ui_kit::ModalButtonStyle::Primary,
            100.0,
            !app.hud_editor.image_draft.is_empty(),
        ) {
            let path = app.hud_editor.image_draft.clone();
            hud_editor::set_style(app, element_id, json!({ "texture_path": path }));
            app.hud_editor.nested = None;
        }
        if ui_kit::modal_button(
            ui,
            icons::X,
            tr(locale, "Cancel"),
            ui_kit::ModalButtonStyle::Secondary,
            100.0,
            true,
        ) {
            app.hud_editor.nested = None;
        }
    });
}

pub(super) fn nested_modal(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(nested) = app.hud_editor.nested.clone() else {
        return;
    };
    let (id, title) = match &nested {
        HudNested::SelectFont => ("hud_select_font", tr(locale, "Add text").to_string()),
        HudNested::SelectFontFor(_, _) => ("hud_select_font_for", tr(locale, "Font").to_string()),
        HudNested::AddImage => ("hud_add_image", tr(locale, "Add image").to_string()),
        HudNested::AssignTexture(_) => (
            "hud_assign_texture",
            tr(locale, "Assign texture").to_string(),
        ),
        HudNested::ConfirmDelete(_, _, label) => (
            "hud_confirm_delete",
            format!("{}: {label}", tr(locale, "Confirm deletion")),
        ),
    };
    let modal = egui::Modal::new(egui::Id::new(id))
        .frame(
            egui::Frame::popup(&ui.ctx().style_of(egui::Theme::Dark))
                .fill(theme::PANEL_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ui, |ui| {
            ui.set_width(320.0);
            ui_kit::modal_title(ui, &title);
            ui.add_space(10.0);
            match &nested {
                HudNested::SelectFont => asset_selector(ui, app, true, None),
                HudNested::SelectFontFor(kind, element_id) => {
                    asset_selector(ui, app, true, Some((*kind, *element_id)))
                }
                HudNested::AddImage => asset_selector(ui, app, false, None),
                HudNested::AssignTexture(element_id) => {
                    texture_selector(ui, app, *element_id);
                }
                HudNested::ConfirmDelete(kind, element_id, _) => {
                    let kind = *kind;
                    let element_id = *element_id;
                    ui_kit::body_text(ui, tr(locale, "Delete this element?"));
                    ui.add_space(12.0);
                    dialog_actions(ui, |ui| {
                        if ui_kit::modal_button(
                            ui,
                            icons::TRASH,
                            tr(locale, "Delete"),
                            ui_kit::ModalButtonStyle::Danger,
                            110.0,
                            true,
                        ) {
                            let command = match kind {
                                HudElementKind::Text => "remove_player_ui_text_box",
                                HudElementKind::Button => "remove_player_ui_button",
                                HudElementKind::Image => "remove_player_ui_image",
                                HudElementKind::Object => "remove_player_ui_object",
                                HudElementKind::TextInput => "remove_player_ui_text_input",
                                HudElementKind::Range => "remove_player_ui_range",
                                HudElementKind::Select => "remove_player_ui_select",
                                HudElementKind::Radio => "remove_player_ui_radio_group",
                                HudElementKind::LifeBar => "remove_player_ui_life_bar",
                            };
                            app.send_engine(json!({ "cmd": command, "id": element_id }));
                            // Borrado (desde cualquier ventana): el elemento ya
                            // no existe, así que su mini se cierra; salir de
                            // edición es solo por ESC (la edición continúa y
                            // la grande, si está abierta, se queda abierta).
                            if app.hud_editor.mini_element == Some((kind, element_id)) {
                                app.hud_editor.mini_element = None;
                            }
                            app.hud_editor.nested = None;
                        }
                        if ui_kit::modal_button(
                            ui,
                            icons::X,
                            tr(locale, "Cancel"),
                            ui_kit::ModalButtonStyle::Secondary,
                            100.0,
                            true,
                        ) {
                            app.hud_editor.nested = None;
                        }
                    });
                }
            }
        });
    if modal.should_close() {
        app.hud_editor.nested = None;
    }
}

/// Elementos del motor para la pantalla en edición. El motor envía el
/// evento con scope/screen_id; si no los incluye, se muestra la lista
/// completa (comportamiento del sidebar React).
pub(super) fn screen_elements(app: &EditorApp) -> Vec<HudElement> {
    let editor_scope = if app.hud_editor.scope == "menu" {
        "menu"
    } else {
        "player"
    };
    let matches_screen = (app.hud_elements.scope.is_empty()
        || app.hud_elements.scope == editor_scope)
        && (app.hud_elements.screen_id.is_empty()
            || app.hud_elements.screen_id == app.hud_editor.screen_id);
    if matches_screen {
        app.hud_elements.items.clone()
    } else {
        Vec::new()
    }
}
