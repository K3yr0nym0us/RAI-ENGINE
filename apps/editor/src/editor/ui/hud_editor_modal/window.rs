use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::hud_editor::{self, HudNested};
use crate::editor::i18n::tr;

use super::super::components as ui_kit;
use super::creation::{
    add_button, add_image, add_object, add_radio, add_range, add_select, add_text, add_text_input,
    creation_button, nested_modal, screen_elements,
};
use super::mini_editor::mini_element_card;

/// Contenido de la ventana NATIVA de config de un elemento HUD colocado.
///
/// Misma lógica que la antigua mini interna (resolución del alta pendiente,
/// diálogos anidados, tarjeta `mini_element_card` con scroll —una columna
/// para ventana angosta) pero dentro
/// del `egui_ctx` propio de `NativeModal::ElementConfig`: sin `egui::Window`
/// interna. El host la crea/destruye con `mini_element` (slot coexistente) y
/// su X nativa limpia el estado vía el handler del host. Los anidados
/// (fuente/textura/borrar) se pintan sobre este ctx con `nested_modal`, y el
/// selector de imagen del alta también (con la modal grande ya cerrada).
/// Mide el alto del cuerpo para el ajuste dinámico de la ventana nativa.
pub(crate) fn show_element_mini_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    // Solo pinta: la resolución del alta vive en `hud_editor::resolve_creation`
    // (por frame en el host). Si viviera aquí, la ventana nunca se crearía
    // porque el slot exige `mini_element` ya fijado para abrirla. Convive con
    // la modal grande abierta (slots independientes); un solo anidado activo
    // a la vez: el de la ventana que lo abrió (ver `nested_modal`).
    if app.preview_playing {
        return;
    }

    // Un solo anidado activo: el de la ventana que lo abrió. Con la grande
    // abierta, `AddImage` vive en su ctx (`show_in_window`), no aquí; los de
    // la tarjeta mini (fuente/textura/borrar) solo llegan por esta ventana
    // mientras su anidado es el activo en `app.hud_editor.nested`.
    let nested_before = app.hud_editor.nested.clone();
    if nested_before.is_some() && !matches!(nested_before, Some(HudNested::AddImage)) {
        nested_modal(ui, app);
    }

    let Some((kind, id)) = app.hud_editor.mini_element else {
        return;
    };
    let Some(element) = screen_elements(app)
        .into_iter()
        .find(|element| element.kind == kind && element.id == id)
    else {
        return;
    };

    let panel = ui_kit::modal_panel(ui, |ui| {
        // MISMO montaje que la modal grande (`show_in_window`): `modal_panel`
        // + `ScrollArea::vertical` con `auto_shrink([true, true])`, sin
        // `max_width` ni `set_width` impuestos. Los añadidos de la ronda
        // anterior (max_width/set_width/auto_shrink false) rompían el
        // layout: el área quedaba más estrecha que el interior del panel y
        // el contenido se pintaba desplazado (con el offset horizontal
        // persistido en el estado del área, ~90px a la izquierda).
        // `offset_x(0.0)` fuerza el offset horizontal a cero en cada frame:
        // este scroll es solo vertical y ningún estado previo (medición a
        // otro ancho) debe desplazar la tarjeta.
        //
        // Alto: el disponible completo del panel, como la grande —sin
        // restar píxeles ni clampar a 160..640—. La resta/clamp anterior
        // dejaba la ventana más alta que el viewport del scroll (hueco
        // vacío bajo el área y scroll aunque el contenido cupiera). Con
        // el disponible entero, `content_size + 32` y el rect del panel
        // coinciden en el pase estable: la ventana dinámica de
        // `modal_window` se ajusta exactamente al contenido (con su tope
        // del 90 % del padre, tras el que sí hay scroll interno).
        let max_height = ui.available_height().max(1.0);
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("hud_editor_mini_scroll", kind.as_str(), id))
            .auto_shrink([true, true])
            .horizontal_scroll_offset(0.0)
            .max_height(max_height)
            .show_viewport(ui, |ui, _viewport| {
                mini_element_card(ui, app, &element);
            });
        scroll.content_size.y + 32.0
    });
    app.hud_editor.mini_content_height = panel.inner.max(panel.response.rect.height());
}

/// Dibuja el cuerpo en la ventana modal externa y mide su alto real.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;

    let mut content_height = 0.0;
    let panel = ui_kit::modal_panel(ui, |ui| {
        let scroll_limit = ui.available_height().max(1.0);
        let scroll = egui::ScrollArea::vertical()
            .id_salt("hud_editor_scroll")
            .auto_shrink([true, true])
            .max_height(scroll_limit)
            .show_viewport(ui, |ui, _viewport| {
                ui_kit::caption(ui, tr(locale, "HUD name"));
                ui.horizontal(|ui| {
                    // Mismo patrón que el renombre de entidades
                    // (`entity_properties_modal.rs`): campo bloqueado hasta
                    // pulsar el lápiz, check para guardar, blur cierra sin
                    // enviar (el rename solo va al confirmar).
                    let buttons_width = 68.0;
                    let field_width =
                        (ui.available_width() - buttons_width - ui.spacing().item_spacing.x)
                            .max(80.0);
                    let editing_name = app.hud_editor.editing_name;
                    let mut name_draft = app.hud_editor.name_draft.clone();
                    let response = ui.add_enabled_ui(editing_name, |ui| {
                        ui_kit::text_field_sized_height(
                            ui,
                            field_width,
                            ui_kit::SMALL_ICON_BUTTON_SIZE,
                            &mut name_draft,
                            tr(locale, "HUD name"),
                        )
                    });
                    app.hud_editor.name_draft = name_draft.clone();
                    let mut save_name = false;
                    let mut cancel_name = false;
                    if !editing_name {
                        if ui_kit::small_icon_button_click(
                            ui,
                            icons::PENCIL,
                            tr(locale, "Edit name"),
                        ) {
                            app.hud_editor.editing_name = true;
                        }
                    } else if ui_kit::small_icon_button_click(
                        ui,
                        icons::CHECK,
                        tr(locale, "Save changes"),
                    ) {
                        save_name = true;
                    }
                    if editing_name && response.inner.lost_focus() {
                        app.hud_editor.editing_name = false;
                    }
                    if editing_name && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        save_name = true;
                    }
                    if editing_name && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        cancel_name = true;
                    }
                    if save_name {
                        hud_editor::rename(app, &name_draft);
                        app.hud_editor.editing_name = false;
                    } else if cancel_name {
                        // Esc restaura el nombre persistido y bloquea.
                        let screens = if app.hud_editor.scope == "menu" {
                            &app.ui_screens.menu
                        } else {
                            &app.ui_screens.player
                        };
                        app.hud_editor.name_draft = screens
                            .iter()
                            .find(|screen| screen.id == app.hud_editor.screen_id)
                            .map(|screen| screen.name.clone())
                            .unwrap_or_default();
                        app.hud_editor.editing_name = false;
                    }
                });
                ui.add_space(12.0);

                // Zona única de alta: pulsar un tipo crea el elemento
                // (mismo comando de siempre) y esta modal PERMANECE abierta
                // (se pueden crear varios seguidos, también tras colocarlos
                // en el viewport); su configuración continúa en la
                // mini-modal flotante. Esta ventana ya no lista los
                // elementos creados (se configuran desde la mini).
                ui_kit::caption(ui, tr(locale, "Add element"));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let w = (ui.available_width() / 2.0 - 4.0).max(80.0);
                    creation_button(ui, app, tr(locale, "Add text"), add_text, w);
                    creation_button(ui, app, tr(locale, "Add button"), add_button, w);
                    creation_button(ui, app, tr(locale, "Text input"), add_text_input, w);
                    creation_button(ui, app, tr(locale, "Range"), add_range, w);
                    creation_button(ui, app, tr(locale, "Select"), add_select, w);
                    creation_button(ui, app, tr(locale, "Radios"), add_radio, w);
                    creation_button(ui, app, tr(locale, "Add image"), add_image, w);
                    let object_label = if app.hud_editor.object_draw_active {
                        tr(locale, "Cancel drawing")
                    } else {
                        tr(locale, "Add object")
                    };
                    creation_button(ui, app, object_label, add_object, w);
                });
            });
        // Sin pie: el cierre es la X de la ventana nativa (solo oculta, vía
        // el handler del host); los cambios ya van comando a comando, en vivo.
        content_height = scroll.content_size.y + 32.0;
    });

    // Si el contenido cabe, el panel ya es la medida exacta. Si quedó limitado
    // por la ventana actual, conservamos la altura deseada para que el host
    // pueda crecer hasta su tope y dejar scroll solo cuando sea necesario.
    app.hud_editor.content_height = content_height.max(panel.response.rect.height());
    // Los borradores de elemento se limpian en `begin_edit`/`end_edit`; esta
    // ventana ya no lista elementos, así que aquí no se poda nada.

    nested_modal(ui, app);
}
