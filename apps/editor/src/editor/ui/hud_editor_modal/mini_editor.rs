use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::hud_editor::{self, HudElement, HudElementKind, HudNested};
use crate::editor::i18n::tr;
use crate::editor::theme;
use rai_engine_core::player_ui::{
    BUTTON_FONT_SIZE_RANGE, BUTTON_PADDING_RANGE, TEXT_FONT_SIZE_RANGE,
};

use super::super::components as ui_kit;
use super::labels::element_label;
use super::property_rows::{
    MINI_SECTION_GAP, animation_picker, effective_color, life_bar_rows, metric_number_input,
    mini_label, open_font_picker, open_texture_picker, options_editor, range_rows, shape_label,
    state_color_cell, z_index_input,
};

/// Fila de texto vertical para la mini-modal: MISMO
/// borrador (`text_drafts`), MISMO `id_salt` (`hud_<kind>_<id>_<field>`),
/// MISMO foco persistido y MISMA semántica de envío por tecla; solo cambia
/// el layout —etiqueta en su propia línea y campo a ancho disponible— para
/// que la tarjeta angosta nunca desborde en horizontal.
fn mini_draft_text_row(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    field: &'static str,
    label: &str,
    motor_value: &str,
    hint: &str,
) -> Option<String> {
    let key = (element.kind, element.id, field);
    let salt = format!("hud_{}_{}_{}", element.kind.as_str(), element.id, field);
    mini_label(ui, label);
    let mut draft = app
        .hud_editor
        .text_drafts
        .entry(key)
        .or_insert_with(|| motor_value.to_string())
        .clone();
    let was_focused = app.hud_editor.text_focused.contains(&key);
    if !was_focused && draft != motor_value {
        draft = motor_value.to_string();
    }
    let width = (ui.available_width() - 4.0).max(40.0);
    let response = ui_kit::text_field_with_id_salt(ui, width, &mut draft, hint, &salt);
    if response.has_focus() {
        app.hud_editor.text_focused.insert(key);
    } else {
        app.hud_editor.text_focused.remove(&key);
    }
    *app.hud_editor.text_drafts.entry(key).or_default() = draft.clone();
    if response.changed() && draft != motor_value {
        Some(draft)
    } else {
        None
    }
}

/// Fila de fuente de la mini-modal: etiqueta en su línea y, en la
/// siguiente, input bloqueado (disabled) con la fuente escogida —su nombre,
/// o la ruta registrada— o «System font» si no hay ninguna, truncado al
/// ancho disponible con el nombre completo en el tooltip; al lado, el
/// botón de texto «Change font» que abre el mismo picker de siempre.
fn mini_font_row(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement, locale: Locale) {
    mini_label(ui, tr(locale, "Font"));
    ui.horizontal(|ui| {
        let font_label = if !element.font_name.trim().is_empty() {
            element.font_name.clone()
        } else if !element.font_path.trim().is_empty() {
            element.font_path.clone()
        } else {
            tr(locale, "System font").to_string()
        };
        let button_label = tr(locale, "Change font").to_string();
        // Ancho del botón según su texto visible en el idioma activo.
        let text_width = ui
            .fonts_mut(|fonts| {
                fonts.layout_job(egui::text::LayoutJob::simple_singleline(
                    button_label.clone(),
                    egui::FontId::proportional(13.0),
                    egui::Color32::WHITE,
                ))
            })
            .rect
            .width();
        let button_width = (text_width + 28.0).clamp(88.0, 200.0);
        let spacing = ui.spacing().item_spacing.x;
        let field_width = (ui.available_width() - button_width - spacing).max(48.0);
        let mut font_display = font_label.clone();
        let response = ui.add_enabled_ui(false, |ui| {
            ui_kit::text_field_sized_height(
                ui,
                field_width,
                ui_kit::SMALL_ICON_BUTTON_SIZE,
                &mut font_display,
                "",
            )
        });
        let _ = response.inner.on_hover_text(font_label);
        if ui_kit::modal_button(
            ui,
            "",
            &button_label,
            ui_kit::ModalButtonStyle::Secondary,
            button_width,
            true,
        ) {
            open_font_picker(app, element);
        }
    });
}

/// Métricas de texto de la mini-modal: Font size, Padding X, Padding Y y
/// zIndex en UNA fila (con wrap a dos filas si el ancho no da: 320px), cada
/// uno con su etiqueta y su stepper numérico vía [`metric_number_input`]
/// (mismos borradores `metric_drafts`, rango
/// `BUTTON_FONT_SIZE_RANGE`/`BUTTON_PADDING_RANGE`, paso 1 —el del slider
/// anterior— y commit al perder el foco/Enter o con ▲/▼, clampado); zIndex
/// conserva su borrador/`id_salt`/commit de [`z_index_input`].
fn mini_font_metric_rows(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    locale: Locale,
) {
    // El valor se pasa clampado al rango, como hacía el slider, para que el
    // borrador nunca nazca fuera de `BUTTON_FONT_SIZE_RANGE`.
    let font_size = element
        .font_size
        .clamp(BUTTON_FONT_SIZE_RANGE.0, BUTTON_FONT_SIZE_RANGE.1);
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Font size"));
            if let Some(font_size) = metric_number_input(
                ui,
                app,
                element,
                "font_size",
                font_size,
                BUTTON_FONT_SIZE_RANGE.0,
                BUTTON_FONT_SIZE_RANGE.1,
                1.0,
            ) {
                hud_editor::set_props(app, element, json!({ "font_size": font_size }));
            }
        });
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Padding X"));
            if let Some(padding_x) = metric_number_input(
                ui,
                app,
                element,
                "padding_x",
                element.padding_x,
                BUTTON_PADDING_RANGE.0,
                BUTTON_PADDING_RANGE.1,
                1.0,
            ) {
                hud_editor::set_props(app, element, json!({ "padding_x": padding_x }));
            }
        });
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Padding Y"));
            if let Some(padding_y) = metric_number_input(
                ui,
                app,
                element,
                "padding_y",
                element.padding_y,
                BUTTON_PADDING_RANGE.0,
                BUTTON_PADDING_RANGE.1,
                1.0,
            ) {
                hud_editor::set_props(app, element, json!({ "padding_y": padding_y }));
            }
        });
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "zIndex"));
            z_index_input(ui, app, element);
        });
    });
}

/// Estados hover/pressed de la mini-modal: celdas ([`state_color_cell`],
/// misma semántica switch+color/`None`/fallbacks) una al lado de la otra
/// con wrap al ancho disponible (dos por fila a 420px; una por fila si no
/// cabe), en el orden hover/pressed fondo/texto de siempre.
fn mini_state_color_rows(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    locale: Locale,
) {
    let fallback_bg = element.background_color.unwrap_or([0.09, 0.10, 0.14, 1.0]);
    let fallback_text = element.text_color.unwrap_or([0.96, 0.97, 1.0, 1.0]);
    ui.add_space(MINI_SECTION_GAP);
    mini_label(ui, tr(locale, "States"));
    type StateCheck<'a> = (&'a str, Option<[f32; 4]>, [f32; 4], &'a str);
    let checks: [StateCheck<'_>; 4] = [
        (
            tr(locale, "Hover background"),
            element.hover_background_color,
            fallback_bg,
            "hover_background_color",
        ),
        (
            tr(locale, "Pressed background"),
            element.pressed_background_color,
            fallback_bg,
            "pressed_background_color",
        ),
        (
            tr(locale, "Hover text"),
            element.hover_text_color,
            fallback_text,
            "hover_text_color",
        ),
        (
            tr(locale, "Pressed text"),
            element.pressed_text_color,
            fallback_text,
            "pressed_text_color",
        ),
    ];
    ui.horizontal_wrapped(|ui| {
        for (label, current, fallback, prop) in checks {
            if let Some(state) = state_color_cell(ui, locale, label, current, fallback) {
                hud_editor::set_props(app, element, json!({ *prop: state }));
            }
        }
    });
}

/// Tarjeta de configuración para la mini-modal NATIVA (ventana estrecha,
/// 420px nominal, usable desde 320px), de una sola columna: cada control
/// ocupa su fila (o filas cortas con `horizontal_wrapped`), todo derivado de
/// `ui.available_width()` y sin ningún ancho fijo. Es la única tarjeta de
/// configuración de elemento: se invoca solo desde
/// `show_element_mini_in_window` (la modal grande no lista elementos).
///
/// Usa los borradores (`text_drafts`, `metric_drafts`, `z_drafts`,
/// `range_drafts`, `options_drafts`), sus `id_salt`, rangos/pasos y
/// `set_props`/`set_style`. Los helpers de campo reutilizables se llaman
/// directamente (`range_rows`, `options_editor`,
/// `metric_number_input`, `state_color_cell` vía `mini_state_color_rows`,
/// `z_index_input`, `open_font_picker`, `open_texture_picker`).
pub(super) fn mini_element_card(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement) {
    let locale = app.cli.locale;
    {
        // Cabecera en una sola fila (arriba de todo): el input del ID
        // bloqueado —no editable, foco imposible— ocupa TODO el ancho que
        // queda tras los iconos de su fila (se encoge primero si la
        // ventana baja a 320px; los iconos nunca se cortan) y al mismo alto
        // que ellos, + iconos con borde: copiar ID, candado, script (solo
        // Button) y papelera. Si la clave es larga para el ancho, el campo
        // deshabilitado la muestra desde el inicio truncada a la derecha y
        // copiar siempre copia la clave COMPLETA. No hay fila de nombre:
        // el elemento ya va identificado en el título de la ventana.
        ui.horizontal(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let icon_count = if matches!(
                element.kind,
                HudElementKind::Button | HudElementKind::LifeBar
            ) {
                4.0
            } else {
                3.0
            };
            let icons_width = icon_count * (ui_kit::SMALL_ICON_BUTTON_SIZE + spacing);
            // Sin techo: el ID se queda con todo el ancho restante de la
            // fila (disponible menos iconos y sus espaciados) y se encoge
            // con la ventana; suelo de seguridad de 40px como el resto de
            // campos de la tarjeta.
            let id_width = (ui.available_width() - icons_width).max(40.0);
            // El identificador estable del elemento es su id numérico.
            let id_text = element.id.to_string();
            let mut id_display = id_text.clone();
            let id_salt = format!("hud_mini_id_{}", element.id);
            ui.add_enabled_ui(false, |ui| {
                ui_kit::text_field_with_id_salt_sized_height(
                    ui,
                    id_width,
                    ui_kit::SMALL_ICON_BUTTON_SIZE,
                    &mut id_display,
                    "",
                    &id_salt,
                );
            });

            if ui_kit::small_icon_button_click(ui, icons::COPY, tr(locale, "Copy element ID")) {
                ui.ctx().copy_text(id_text);
            }

            let mut locked = element.locked;
            if ui_kit::small_icon_button_click(
                ui,
                if locked {
                    icons::LOCK
                } else {
                    icons::LOCK_OPEN
                },
                if locked {
                    tr(locale, "Unlock element")
                } else {
                    tr(locale, "Lock element (cannot move in viewport)")
                },
            ) {
                locked = !locked;
                hud_editor::set_props(app, element, json!({ "locked": locked }));
            }

            if matches!(
                element.kind,
                HudElementKind::Button | HudElementKind::LifeBar
            ) && ui_kit::small_icon_button_click(ui, icons::CODE, tr(locale, "Edit script"))
            {
                app.hud_editor.open = false;
                app.left_sidebar.ui_screen_script =
                    Some(crate::editor::ui::sidebar_left::UiScreenScriptDraft {
                        scope: app.hud_editor.scope.clone(),
                        id: app.hud_editor.screen_id.clone(),
                        name: format!("{} · #{}", element_label(element, locale), element.id),
                        source: element.script_rhai.clone(),
                        open_key: String::new(),
                        element_id: Some(element.id),
                        element_kind: Some(element.kind.as_str().to_string()),
                    });
            }

            if ui_kit::solid_icon_button_click(
                ui,
                icons::TRASH,
                tr(locale, "Delete element"),
                theme::DANGER,
                true,
            ) {
                let id = element.id;
                let kind = element.kind;
                let label = element_label(element, locale);
                app.hud_editor.nested = Some(HudNested::ConfirmDelete(kind, id, label));
            }
        });
        if !matches!(
            element.kind,
            HudElementKind::Text | HudElementKind::Image | HudElementKind::Object
        ) {
            ui.add_space(MINI_SECTION_GAP);
            if let Some(value) = mini_draft_text_row(
                ui,
                app,
                element,
                "label",
                tr(locale, "Label"),
                &element.user_label,
                "",
            ) {
                hud_editor::set_props(app, element, json!({ "label": value }));
            }
        }
        // Placeholder por encima del Initial text (solo TextInput): mismo
        // borrador (`text_drafts`, campo `placeholder`), mismo `id_salt` y
        // mismo commit de siempre; solo cambia el orden de las filas.
        if element.kind == HudElementKind::TextInput {
            ui.add_space(MINI_SECTION_GAP);
            if let Some(placeholder) = mini_draft_text_row(
                ui,
                app,
                element,
                "placeholder",
                tr(locale, "Placeholder"),
                &element.placeholder,
                tr(locale, "Placeholder"),
            ) {
                hud_editor::set_props(app, element, json!({ "placeholder": placeholder }));
            }
        }

        // Texto (decorativo/botón/input) y fuente: un campo por fila.
        if matches!(
            element.kind,
            HudElementKind::Text | HudElementKind::Button | HudElementKind::TextInput
        ) {
            ui.add_space(MINI_SECTION_GAP);
            let text_label = if element.kind == HudElementKind::TextInput {
                tr(locale, "Initial text")
            } else {
                tr(locale, "Text")
            };
            if let Some(text) = mini_draft_text_row(
                ui,
                app,
                element,
                "text",
                text_label,
                &element.label,
                tr(locale, "Text"),
            ) {
                hud_editor::set_props(app, element, json!({ "text": text }));
            }
            ui.add_space(MINI_SECTION_GAP);
            mini_font_row(ui, app, element, locale);
            if element.kind == HudElementKind::Text {
                // Text color + Font size + zIndex en UNA fila (misma fila
                // con wrap que los colores del botón): etiqueta sobre cada
                // control; a 320px el stepper que no quepa baja envolviendo.
                // Color de texto de la caja: sin `transparency_text` que
                // multiplicar (la caja no lo tiene); el alfa manda el RGBA
                // tal cual, como el color de texto del botón sin su factor.
                // Sin Padding X/Y (la caja no tiene padding en el modelo):
                // el glifo se dibuja dentro del rect que fijan drag/resize.
                // Font size y zIndex usan sus drafts (`metric_drafts` /
                // `z_drafts`), `id_salt`, rangos y commits.
                ui.add_space(MINI_SECTION_GAP);
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        mini_label(ui, tr(locale, "Text color"));
                        let mut rgba = element.text_color.unwrap_or([1.0, 1.0, 1.0, 1.0]);
                        if ui_kit::color_edit_button_rgba(ui, &mut rgba) {
                            hud_editor::set_props(app, element, json!({ "text_color": rgba }));
                        }
                    });
                    ui.vertical(|ui| {
                        mini_label(ui, tr(locale, "Font size"));
                        let font_size = element
                            .font_size
                            .clamp(TEXT_FONT_SIZE_RANGE.0, TEXT_FONT_SIZE_RANGE.1);
                        if let Some(font_size) = metric_number_input(
                            ui,
                            app,
                            element,
                            "font_size",
                            font_size,
                            TEXT_FONT_SIZE_RANGE.0,
                            TEXT_FONT_SIZE_RANGE.1,
                            1.0,
                        ) {
                            hud_editor::set_props(app, element, json!({ "font_size": font_size }));
                        }
                    });
                    ui.vertical(|ui| {
                        mini_label(ui, tr(locale, "zIndex"));
                        z_index_input(ui, app, element);
                    });
                });
            }
        }

        if matches!(
            element.kind,
            HudElementKind::Select | HudElementKind::Radio | HudElementKind::LifeBar
        ) {
            ui.add_space(MINI_SECTION_GAP);
            mini_font_row(ui, app, element, locale);
        }

        if matches!(
            element.kind,
            HudElementKind::Button
                | HudElementKind::TextInput
                | HudElementKind::Select
                | HudElementKind::Radio
        ) {
            ui.add_space(MINI_SECTION_GAP);
            mini_font_metric_rows(ui, app, element, locale);
        } else if element.kind != HudElementKind::Text && element.kind != HudElementKind::LifeBar {
            // Sin métricas de fuente: el zIndex va solo, con la misma celda
            // (etiqueta sobre stepper) en la posición del bloque de métricas.
            // Text no llega aquí: su Font size y zIndex van junto al
            // Text color (ver la sección Text arriba). LifeBar tampoco: su
            // fila Font size + zIndex va en `life_bar_rows`.
            ui.add_space(MINI_SECTION_GAP);
            ui.vertical(|ui| {
                mini_label(ui, tr(locale, "zIndex"));
                z_index_input(ui, app, element);
            });
        }

        if element.kind == HudElementKind::TextInput {
            // Max length + Read only en UNA fila: stepper compacto (76px,
            // como los de la fila de métricas) y switch a su lado, con su
            // etiqueta encima de cada uno. Mismo borrador (`range_drafts`,
            // campo `max_length`), mismo `id_salt`, mismo rango/paso y
            // mismo parseo/commit de siempre; solo cambia el ancho.
            ui.add_space(MINI_SECTION_GAP);
            let mut committed_max: Option<u32> = None;
            ui.horizontal_wrapped(|ui| {
                ui.vertical(|ui| {
                    mini_label(ui, tr(locale, "Max length"));
                    let draft = app
                        .hud_editor
                        .range_drafts
                        .entry((element.id, "max_length"))
                        .or_default();
                    let salt = format!("hud_maxlen_{}", element.id);
                    let width = 76.0_f32.min((ui.available_width() - 4.0).max(40.0));
                    if let Some(value) = ui_kit::number_input_stepper(
                        ui,
                        width,
                        draft,
                        element.max_length as f32,
                        0.0,
                        f32::MAX,
                        1.0,
                        &salt,
                    ) {
                        let parsed = value.max(0.0) as u32;
                        draft.force(parsed as f32);
                        if parsed != element.max_length {
                            committed_max = Some(parsed);
                        }
                    }
                });
                ui.vertical(|ui| {
                    mini_label(ui, tr(locale, "Read only"));
                    let mut read_only = element.read_only;
                    if ui_kit::switch_value(ui, &mut read_only, "")
                        && read_only != element.read_only
                    {
                        hud_editor::set_props(app, element, json!({ "read_only": read_only }));
                    }
                });
            });
            if let Some(parsed) = committed_max {
                hud_editor::set_props(app, element, json!({ "max_length": parsed }));
            }
        }

        if element.kind == HudElementKind::Range {
            range_rows(ui, app, element, locale);
        }

        if element.kind == HudElementKind::LifeBar {
            life_bar_rows(ui, app, element, locale);
        }

        if matches!(element.kind, HudElementKind::Select | HudElementKind::Radio) {
            ui.add_space(MINI_SECTION_GAP);
            mini_label(ui, tr(locale, "Options"));
            options_editor(ui, app, element, locale);
        }

        if element.kind == HudElementKind::Button {
            ui.add_space(MINI_SECTION_GAP);
            // Background/Text/Border/Border weight uno al lado del otro:
            // etiqueta sobre su swatch (o su stepper), misma fila con wrap
            // (2+2 si a 320px no caben las 4 columnas).
            ui.horizontal_wrapped(|ui| {
                ui.vertical(|ui| {
                    mini_label(ui, tr(locale, "Background color"));
                    if let Some(color) = element.background_color {
                        let mut rgba = effective_color(color, element.transparency_background);
                        if ui_kit::color_edit_button_rgba(ui, &mut rgba) {
                            hud_editor::set_props(
                                app,
                                element,
                                json!({ "background_color": rgba }),
                            );
                        }
                    }
                });
                ui.vertical(|ui| {
                    mini_label(ui, tr(locale, "Text color"));
                    if let Some(color) = element.text_color {
                        let mut rgba = effective_color(color, element.transparency_text);
                        if ui_kit::color_edit_button_rgba(ui, &mut rgba) {
                            hud_editor::set_props(app, element, json!({ "text_color": rgba }));
                        }
                    }
                });
                ui.vertical(|ui| {
                    mini_label(ui, tr(locale, "Border color"));
                    if let Some(color) = element.border_color {
                        let mut rgba = color;
                        if ui_kit::color_edit_button_rgba(ui, &mut rgba) {
                            hud_editor::set_props(app, element, json!({ "border_color": rgba }));
                        }
                    }
                });
                ui.vertical(|ui| {
                    mini_label(ui, tr(locale, "Border weight"));
                    if let Some(border_weight) = metric_number_input(
                        ui,
                        app,
                        element,
                        "border_weight",
                        element.border_weight,
                        0.0,
                        8.0,
                        0.5,
                    ) {
                        hud_editor::set_props(
                            app,
                            element,
                            json!({ "border_weight": border_weight }),
                        );
                    }
                });
            });
            ui.add_space(MINI_SECTION_GAP);
            mini_label(ui, tr(locale, "Shape"));
            let options: Vec<(String, String)> = rai_engine_core::player_ui::BUTTON_SHAPE_TYPES
                .iter()
                .map(|shape| ((*shape).to_string(), shape_label(locale, shape)))
                .collect();
            let current = if element.shape_type.is_empty() {
                "rect"
            } else {
                element.shape_type.as_str()
            };
            let mut selected = Some(current.to_string());
            let combo_id = format!("hud_button_shape_{}", element.id);
            let combo_width = (ui.available_width() - 4.0).max(60.0);
            if ui_kit::combo_string(ui, &combo_id, combo_width, &options, &mut selected)
                && let Some(shape) = selected
                && shape != element.shape_type
            {
                hud_editor::set_props(app, element, json!({ "shape_type": shape }));
            }
            // Rounding solo en rect (las demás formas ya tienen silueta).
            if !matches!(
                element.shape_type.as_str(),
                "circle" | "diamond" | "triangle"
            ) {
                ui.add_space(MINI_SECTION_GAP);
                mini_label(ui, tr(locale, "Rounding"));
                let mut round = element.round.clamp(0.0, 64.0);
                if ui_kit::range_slider(ui, &mut round, 0.0, 64.0, 1.0, theme::CONTROL_BLUE) {
                    hud_editor::set_props(app, element, json!({ "round": round }));
                }
            }
            mini_state_color_rows(ui, app, element, locale);
            if app.hud_editor.scope == "menu" {
                ui.add_space(MINI_SECTION_GAP);
                super::sound_rows::element_sounds(ui, app, element);
            }
        }

        if element.kind == HudElementKind::Object {
            ui.add_space(MINI_SECTION_GAP);
            ui.horizontal_wrapped(|ui| {
                if ui_kit::small_icon_button_click(ui, icons::IMAGE, tr(locale, "Assign texture")) {
                    open_texture_picker(app, element);
                }
                if let Some(color) = element.fill_color {
                    let mut rgba = color;
                    if ui_kit::color_edit_button_rgba(ui, &mut rgba) {
                        hud_editor::set_style(
                            app,
                            element.id,
                            json!({
                                "fill_color": [rgba[0], rgba[1], rgba[2], rgba[3]],
                                "live": true,
                            }),
                        );
                    }
                }
            });
        }

        // Animaciones de entrada y salida para TODOS los tipos de elemento
        // (botones, textos, imágenes, objetos, comunes y barras de vida).
        ui.add_space(MINI_SECTION_GAP);
        animation_picker(
            ui,
            app,
            element,
            locale,
            "Enter animation",
            element.animation,
            element.animation_duration,
            element.animation_delay,
            element.animation_loop,
            "hud_enter_animation",
            "animation",
            "animation_duration",
            "animation_delay",
            "animation_loop",
            "enter",
        );
        ui.add_space(MINI_SECTION_GAP);
        animation_picker(
            ui,
            app,
            element,
            locale,
            "Exit animation",
            element.exit_animation,
            element.exit_animation_duration,
            element.exit_animation_delay,
            element.exit_animation_loop,
            "hud_exit_animation",
            "exit_animation",
            "exit_animation_duration",
            "exit_animation_delay",
            "exit_animation_loop",
            "exit",
        );
    }
    ui.add_space(4.0);
}
