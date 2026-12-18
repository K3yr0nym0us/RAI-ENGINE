//! Contenido de la ventana nativa del editor de HUD.
//!
//! Nombre del HUD editable y zona única de alta de elementos (la ventana
//! grande ya no lista los elementos creados: estos se configuran desde la
//! mini-modal al clic derecho o tras el alta). Submodales para elegir
//! fuente/imagen o confirmar borrados. La vista usa el catálogo compartido
//! de componentes UI.

use egui::{Align, Layout};
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::hud_editor::{self, HudElement, HudElementKind, HudNested};
use crate::editor::i18n::tr;
use crate::editor::theme;
use rai_engine_core::player_ui::{
    ANIMATION_DELAY_RANGE, ANIMATION_DURATION_RANGE, BUTTON_FONT_SIZE_RANGE, BUTTON_PADDING_RANGE,
    HudElementAnimation, TEXT_FONT_SIZE_RANGE,
};

use super::components as ui_kit;

/// Etiqueta localizada del elemento para el título de su ventana nativa de
/// configuración (badge de tipo + nombre/clave, sin viñeta de acordeón).
pub(crate) fn element_mini_title(element: &HudElement, locale: Locale) -> String {
    let label = element_label(element, locale);
    let badge = element_badge(element, locale);
    if badge.is_empty() {
        label
    } else {
        format!("{badge} · {label}")
    }
}

fn element_label(element: &HudElement, locale: Locale) -> String {
    let header = match element.kind {
        HudElementKind::TextInput
        | HudElementKind::Range
        | HudElementKind::Select
        | HudElementKind::Radio
        | HudElementKind::LifeBar => {
            if !element.key.trim().is_empty() {
                element.key.clone()
            } else {
                element.label.clone()
            }
        }
        _ => element
            .text_value
            .as_ref()
            .map_or(element.label.as_str(), |text| text.source_text())
            .to_string(),
    };
    if header.trim().is_empty() {
        match element.kind {
            HudElementKind::Text => tr(locale, "Empty text").to_string(),
            HudElementKind::Button => tr(locale, "Button").to_string(),
            HudElementKind::Image => tr(locale, "Empty image").to_string(),
            HudElementKind::Object => format!("{} #{}", tr(locale, "Object"), element.id),
            HudElementKind::TextInput => tr(locale, "Text input").to_string(),
            HudElementKind::Range => tr(locale, "Range").to_string(),
            HudElementKind::Select => tr(locale, "Select").to_string(),
            HudElementKind::Radio => tr(locale, "Radios").to_string(),
            HudElementKind::LifeBar => tr(locale, "Life bar").to_string(),
        }
    } else {
        header
    }
}

fn element_badge(element: &HudElement, locale: Locale) -> String {
    match element.kind {
        HudElementKind::TextInput => tr(locale, "Text input").to_string(),
        HudElementKind::Range => tr(locale, "Range").to_string(),
        HudElementKind::Select => tr(locale, "Select").to_string(),
        HudElementKind::Radio => tr(locale, "Radios").to_string(),
        HudElementKind::LifeBar => tr(locale, "Life bar").to_string(),
        _ => String::new(),
    }
}

fn z_index_input(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement) {
    let mut committed = None;
    {
        let draft = app.hud_editor.z_drafts.entry(element.id).or_default();
        let salt = format!("hud_zindex_{}", element.id);
        let width = 76.0_f32.min((ui.available_width() - 4.0).max(40.0));
        if let Some(value) = ui_kit::number_input_stepper(
            ui,
            width,
            draft,
            element.z_index as f32,
            -999.0,
            9999.0,
            1.0,
            &salt,
        ) {
            let z = (value.round() as i32).clamp(-999, 9999);
            draft.force(z as f32);
            if z != element.z_index {
                committed = Some(z);
            }
        }
    }
    if let Some(z) = committed {
        hud_editor::set_props(app, element, json!({ "z_index": z }));
    }
}

fn open_font_picker(app: &mut EditorApp, element: &HudElement) {
    app.hud_editor.font_draft = if element.font_path.trim().is_empty() {
        app.assets
            .fonts
            .first()
            .map(|font| font.path.clone())
            .unwrap_or_default()
    } else {
        element.font_path.clone()
    };
    app.hud_editor.nested = Some(HudNested::SelectFontFor(element.kind, element.id));
}

/// Color RGBA efectivo para el picker: el motor multiplica `color[3]` por la
/// transparencia persistida, así que el selector muestra el alfa resultante.
fn effective_color(color: [f32; 4], transparency: f32) -> [f32; 4] {
    [
        color[0],
        color[1],
        color[2],
        (color[3] * transparency.clamp(0.0, 1.0)).clamp(0.0, 1.0),
    ]
}

fn animation_label(locale: Locale, animation: HudElementAnimation) -> String {
    match animation {
        HudElementAnimation::None => tr(locale, "None").to_string(),
        HudElementAnimation::FadeIn => tr(locale, "Fade in").to_string(),
        HudElementAnimation::FadeOut => tr(locale, "Fade out").to_string(),
        HudElementAnimation::SlideInFromBottom => tr(locale, "Slide in from bottom").to_string(),
        HudElementAnimation::ScaleIn => tr(locale, "Scale in").to_string(),
        HudElementAnimation::Pulse => tr(locale, "Pulse").to_string(),
        HudElementAnimation::Float => tr(locale, "Float").to_string(),
    }
}

fn single_prop(key: &'static str, value: serde_json::Value) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert(key.to_string(), value);
    serde_json::Value::Object(map)
}

/// Props de un cambio de dropdown de animación: el campo persistido y la
/// petición de preview inmediato en edición para la dirección elegida.
fn animation_change_props(
    field_animation: &'static str,
    preview_phase: &'static str,
    animation: HudElementAnimation,
) -> serde_json::Value {
    let mut props = serde_json::Map::new();
    props.insert(field_animation.to_string(), json!(animation.as_str()));
    props.insert("preview_animation".to_string(), json!(preview_phase));
    serde_json::Value::Object(props)
}

/// Selector de una animación (entrada o salida) con su duración, retraso y
/// bucle. `field_*` son los nombres de los props JSON que entiende el motor.
#[allow(clippy::too_many_arguments)]
fn animation_picker(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    locale: Locale,
    label: &'static str,
    animation: HudElementAnimation,
    duration_value: f32,
    delay_value: f32,
    looping_value: bool,
    combo_prefix: &str,
    field_animation: &'static str,
    field_duration: &'static str,
    field_delay: &'static str,
    field_loop: &'static str,
    preview_phase: &'static str,
) {
    mini_label(ui, tr(locale, label));
    let options: Vec<(String, String)> = HudElementAnimation::ALL
        .iter()
        .map(|animation| {
            (
                animation.as_str().to_string(),
                animation_label(locale, *animation),
            )
        })
        .collect();
    let mut selected = Some(animation.as_str().to_string());
    let combo_id = format!("{combo_prefix}_{}", element.id);
    let combo_width = (ui.available_width() - 4.0).max(60.0);
    if ui_kit::combo_string(ui, &combo_id, combo_width, &options, &mut selected)
        && let Some(value) = selected
        && let Some(parsed) = HudElementAnimation::parse(&value)
        && parsed != animation
    {
        // Solo al cambiar de verdad la animación elegida: aplica el prop y
        // pide al motor un preview inmediato en edición (una pasada).
        hud_editor::set_props(
            app,
            element,
            animation_change_props(field_animation, preview_phase, parsed),
        );
    }
    if animation.is_animated() {
        ui.add_space(MINI_SECTION_GAP);
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                mini_label(ui, tr(locale, "Duration"));
                let duration =
                    duration_value.clamp(ANIMATION_DURATION_RANGE.0, ANIMATION_DURATION_RANGE.1);
                if let Some(value) = metric_number_input(
                    ui,
                    app,
                    element,
                    field_duration,
                    duration,
                    ANIMATION_DURATION_RANGE.0,
                    ANIMATION_DURATION_RANGE.1,
                    0.1,
                ) {
                    hud_editor::set_props(app, element, single_prop(field_duration, json!(value)));
                }
            });
            ui.vertical(|ui| {
                mini_label(ui, tr(locale, "Delay"));
                let delay = delay_value.clamp(ANIMATION_DELAY_RANGE.0, ANIMATION_DELAY_RANGE.1);
                if let Some(value) = metric_number_input(
                    ui,
                    app,
                    element,
                    field_delay,
                    delay,
                    ANIMATION_DELAY_RANGE.0,
                    ANIMATION_DELAY_RANGE.1,
                    0.1,
                ) {
                    hud_editor::set_props(app, element, single_prop(field_delay, json!(value)));
                }
            });
            ui.vertical(|ui| {
                mini_label(ui, tr(locale, "Loop"));
                let mut looping = looping_value;
                if ui_kit::switch_value(ui, &mut looping, "") && looping != looping_value {
                    hud_editor::set_props(app, element, single_prop(field_loop, json!(looping)));
                }
            });
        });
    }
}

fn shape_label(locale: Locale, shape_type: &str) -> String {
    match shape_type {
        "circle" => tr(locale, "Circle").to_string(),
        "diamond" => tr(locale, "Diamond").to_string(),
        "triangle" => tr(locale, "Triangle").to_string(),
        _ => tr(locale, "Rectangle").to_string(),
    }
}

/// Input numérico de métrica persistido (`NumberDraft` por `(id, campo)`)
/// con botones ▲/▼: commitea al perder el foco/Enter o al pulsar un botón,
/// siempre con el valor clampado a `[min, max]`.
/// Devuelve el valor a enviar si difiere del actual del elemento.
fn metric_number_input(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    field: &'static str,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
) -> Option<f32> {
    let mut committed = None;
    {
        let draft = app
            .hud_editor
            .metric_drafts
            .entry((element.id, field))
            .or_default();
        let salt = format!("hud_metric_{}_{}", element.id, field);
        let width = 76.0_f32.min((ui.available_width() - 4.0).max(40.0));
        if let Some(clamped) =
            ui_kit::number_input_stepper(ui, width, draft, value, min, max, step, &salt)
        {
            committed = Some(clamped);
        }
    }
    committed
}

/// Fila de un color de estado en formato compacto 2×2: etiqueta, switch y,
/// si está fijado, su selector de color en la misma fila.
fn state_color_cell(
    ui: &mut egui::Ui,
    locale: Locale,
    label: &str,
    current: Option<[f32; 4]>,
    fallback: [f32; 4],
) -> Option<Option<[f32; 4]>> {
    let mut action = None;
    ui.vertical(|ui| {
        mini_label(ui, label);
        ui.horizontal(|ui| {
            let mut enabled = current.is_some();
            if ui_kit::switch_value(ui, &mut enabled, "") {
                action = Some(if enabled {
                    Some(current.unwrap_or(fallback))
                } else {
                    None
                });
                return;
            }
            if let Some(mut rgba) = current
                && ui_kit::color_edit_button_rgba(ui, &mut rgba)
            {
                action = Some(Some(rgba));
            }
        });
    });
    let _ = locale;
    action
}

/// Editor mínimo de la lista de opciones de un select/radio: filas
/// texto+borrar, selección por clic y «Añadir opción». El borrador vive en
/// `options_drafts`; cada cambio se envía completo (lista corta, sin cursor
/// en juego: las filas usan borrador estable por índice).
fn options_editor(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement, locale: Locale) {
    let key = (element.kind, element.id);
    let focused_row = app.hud_editor.option_edit_index;
    let draft = app
        .hud_editor
        .options_drafts
        .entry(key)
        .or_insert_with(|| element.options.clone())
        .clone();
    // Sin edición en curso sobre la lista, el borrador sigue al motor.
    if focused_row.map(|(k, _)| k) != Some(key) {
        let fresh = app
            .hud_editor
            .options_drafts
            .entry(key)
            .or_insert_with(|| element.options.clone());
        *fresh = element.options.clone();
    }
    let mut working = app
        .hud_editor
        .options_drafts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| element.options.clone());
    let mut changed_list: Option<Vec<String>> = None;
    let mut changed_selected: Option<usize> = None;

    for index in 0..working.len() {
        ui.horizontal(|ui| {
            let selected = element.selected_index == index;
            if ui_kit::small_icon_button_click(
                ui,
                if selected {
                    icons::CHECK_CIRCLE
                } else {
                    icons::CIRCLE
                },
                tr(locale, "Selected"),
            ) {
                changed_selected = Some(index);
            }
            let editing = focused_row == Some((key, index));
            let salt = format!(
                "hud_option_{}_{}_{index}",
                element.kind.as_str(),
                element.id
            );
            let mut text = working[index].clone();
            let focused_before = ui
                .ctx()
                .memory(|memory| memory.focused() == Some(ui.make_persistent_id(&salt)));
            if !focused_before && !editing {
                text = element.options.get(index).cloned().unwrap_or_default();
            }
            let width = (ui.available_width() - 40.0).clamp(40.0, 320.0);
            let response = ui_kit::text_field_with_id_salt(ui, width, &mut text, "", &salt);
            if response.gained_focus() {
                app.hud_editor.option_edit_index = Some((key, index));
            }
            if response.lost_focus() && app.hud_editor.option_edit_index == Some((key, index)) {
                app.hud_editor.option_edit_index = None;
            }
            if response.changed() {
                working[index] = text;
                changed_list = Some(working.clone());
            }
            if ui_kit::small_icon_button_click(ui, icons::TRASH, tr(locale, "Delete option"))
                && working.len() > 1
            {
                working.remove(index);
                changed_list = Some(working.clone());
                if element.selected_index >= working.len() {
                    changed_selected = Some(working.len() - 1);
                }
            }
        });
    }

    if ui_kit::small_icon_button_click(ui, icons::PLUS, tr(locale, "Add option")) {
        working.push(String::new());
        changed_list = Some(working.clone());
        app.hud_editor.option_edit_index = Some((key, working.len() - 1));
    }

    if let Some(list) = changed_list {
        app.hud_editor.options_drafts.insert(key, list.clone());
        let mut props = json!({ "options": list });
        if let Some(selected) = changed_selected {
            props["selected_index"] = json!(selected);
        }
        hud_editor::set_props(app, element, props);
    } else if let Some(selected) = changed_selected {
        hud_editor::set_props(app, element, json!({ "selected_index": selected }));
    }
    let _ = draft;
}

fn range_rows(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement, locale: Locale) {
    ui.add_space(MINI_SECTION_GAP);
    let mut committed: Option<Value> = None;
    for (label, field, current) in [
        (tr(locale, "Minimum"), "min", element.range_min),
        (tr(locale, "Maximum"), "max", element.range_max),
        (tr(locale, "Step"), "step", element.range_step),
        (tr(locale, "Value"), "value", element.range_value),
    ] {
        // Los botones avanzan de uno en uno: en min/max/value, un paso del
        // propio rango; en el campo step, una décima de ese paso. Sin cotas
        // nuevas salvo step >= 0 (el motor ya lo fuerza con `max(0.0)`).
        let (min_bound, button_step) = if field == "step" {
            (
                0.0,
                if element.range_step > 0.0 {
                    element.range_step / 10.0
                } else {
                    0.1
                },
            )
        } else {
            (
                f32::MIN,
                if element.range_step > 0.0 {
                    element.range_step
                } else {
                    1.0
                },
            )
        };
        ui.horizontal(|ui| {
            mini_label(ui, label);
            let salt = format!("hud_range_{}_{}", element.id, field);
            let width = (ui.available_width() - 4.0).clamp(40.0, 320.0);
            let draft = app
                .hud_editor
                .range_drafts
                .entry((element.id, field))
                .or_default();
            if let Some(parsed) = ui_kit::number_input_stepper(
                ui,
                width,
                draft,
                current,
                min_bound,
                f32::MAX,
                button_step,
                &salt,
            ) {
                committed = Some(json!({ format!("range_{field}"): parsed }));
            }
        });
    }
    if let Some(props) = committed {
        hud_editor::set_props(app, element, props);
    }
}

/// Sección de la barra de vida en la mini-modal: montos (máxima/actual) con
/// steppers numéricos, switch de texto, colores de fondo/relleno/texto/borde,
/// grosor de borde, radio de esquina y tamaño de fuente + zIndex. Reusa los
/// borradores `metric_drafts` y los mismos `set_props` que el botón; el
/// relleno viaja como `fill_color` (nuevo campo del estilo HUD).
fn life_bar_rows(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement, locale: Locale) {
    ui.add_space(MINI_SECTION_GAP);
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Max health"));
            if let Some(value) = metric_number_input(
                ui,
                app,
                element,
                "life_max_health",
                element.life_max_health.max(1.0),
                1.0,
                1_000_000_000.0,
                1.0,
            ) {
                hud_editor::set_props(app, element, json!({ "life_max_health": value }));
            }
        });
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Current health"));
            if let Some(value) = metric_number_input(
                ui,
                app,
                element,
                "life_current_health",
                element
                    .life_current_health
                    .clamp(0.0, element.life_max_health.max(1.0)),
                0.0,
                element.life_max_health.max(1.0),
                1.0,
            ) {
                hud_editor::set_props(app, element, json!({ "life_current_health": value }));
            }
        });
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Show text"));
            let mut show_text = element.life_show_text;
            if ui_kit::switch_value(ui, &mut show_text, "") && show_text != element.life_show_text {
                hud_editor::set_props(app, element, json!({ "life_show_text": show_text }));
            }
        });
        ui.vertical(|ui| {
            let mut active = element.life_active;
            if ui_kit::check_value(
                ui,
                &mut active,
                tr(locale, "Active life bar"),
                tr(locale, "Activate this element"),
            )
            .changed()
                && active != element.life_active
            {
                hud_editor::set_props(app, element, json!({ "life_active": active }));
            }
        });
    });

    ui.add_space(MINI_SECTION_GAP);
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Background color"));
            if let Some(color) = element.background_color {
                let mut rgba = effective_color(color, element.transparency_background);
                if ui_kit::color_edit_button_rgba(ui, &mut rgba) {
                    hud_editor::set_props(app, element, json!({ "background_color": rgba }));
                }
            }
        });
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Fill color"));
            if let Some(color) = element.fill_color {
                let mut rgba = effective_color(color, element.transparency_fill);
                if ui_kit::color_edit_button_rgba(ui, &mut rgba) {
                    hud_editor::set_props(app, element, json!({ "fill_color": rgba }));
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
                hud_editor::set_props(app, element, json!({ "border_weight": border_weight }));
            }
        });
    });

    ui.add_space(MINI_SECTION_GAP);
    mini_label(ui, tr(locale, "Rounding"));
    let mut round = element.round.clamp(0.0, 64.0);
    if ui_kit::range_slider(ui, &mut round, 0.0, 64.0, 1.0, theme::CONTROL_BLUE) {
        hud_editor::set_props(app, element, json!({ "round": round }));
    }

    ui.add_space(MINI_SECTION_GAP);
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            mini_label(ui, tr(locale, "Font size"));
            let font_size = element
                .font_size
                .clamp(BUTTON_FONT_SIZE_RANGE.0, BUTTON_FONT_SIZE_RANGE.1);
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
            mini_label(ui, tr(locale, "zIndex"));
            z_index_input(ui, app, element);
        });
    });
}

fn open_texture_picker(app: &mut EditorApp, element: &HudElement) {
    app.hud_editor.image_draft = element
        .texture_path
        .clone()
        .filter(|path| !path.trim().is_empty())
        .unwrap_or_else(|| {
            app.assets
                .hud_images
                .first()
                .map(|image| image.path.clone())
                .unwrap_or_default()
        });
    app.hud_editor.nested = Some(HudNested::AssignTexture(element.id));
}

/// Respiro vertical uniforme antes de cada bloque etiqueta+campo de la
/// mini-modal (una sola constante): el mismo valor que el
/// `item_spacing.y` del tema.
const MINI_SECTION_GAP: f32 = 6.0;

/// Etiqueta de campo de la mini-modal: el `tiny` del catálogo (9.5px) se
/// quedaba pequeño en la ventana de 420px; mismo color atenuado a 12px,
/// con el tamaño escrito una sola vez aquí. Solo mini (la grande usa
/// `caption` y no se toca).
fn mini_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(12.0)
            .color(theme::TEXT_MUTED),
    );
}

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
/// 420px nominal, usable desde 320px). Función de presentación NUEVA, de
/// una sola columna: cada control ocupa su fila (o filas cortas con
/// `horizontal_wrapped`), todo derivado de `ui.available_width()` y sin
/// ningún ancho fijo. Esta tarjeta es la única de configuración de
/// elemento: se invoca solo desde `show_element_mini_in_window` (la modal
/// grande ya no lista elementos).
///
/// Los datos se reutilizan tal cual: mismos borradores (`text_drafts`,
/// `metric_drafts`, `z_drafts`, `range_drafts`, `options_drafts`), mismos
/// `id_salt`, mismos rangos/pasos y mismos `set_props`/`set_style` que la
/// configuración anterior. Los helpers de campo reutilizables se llaman
/// directamente (`range_rows`, `options_editor`,
/// `metric_number_input`, `state_color_cell` vía `mini_state_color_rows`,
/// `z_index_input`, `open_font_picker`, `open_texture_picker`).
fn mini_element_card(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement) {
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
            // Tipos sin clave autogenerada (Text/Image/Object): se muestra
            // y copia el id numérico; con clave, la clave tal cual.
            let id_text = if element.key.trim().is_empty() {
                element.id.to_string()
            } else {
                element.key.clone()
            };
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

            if ui_kit::small_icon_button_click(ui, icons::COPY, tr(locale, "Copy script key")) {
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
                        name: format!("{} · #{}", element.label, element.id),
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
                // Font size y zIndex conservan sus drafts (`metric_drafts` /
                // `z_drafts`), `id_salt`, rangos y commits de la antigua
                // fila de métricas separada.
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

/// Botón de la zona única de alta: ejecuta el alta de siempre (payload y
/// pendiente) en `on_add`, SIN cerrar la modal grande: con la grilla
/// visible la grande solo se cierra por su X (o al salir de la edición).
fn creation_button(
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

fn add_text(app: &mut EditorApp) {
    // El alta nace con la fuente por defecto del motor, sin abrir selector.
    // La modal grande PERMANECE abierta (se pueden insertar varios seguidos);
    // al resolverse el pendiente, la mini nativa abre conviviendo con ella.
    hud_editor::add_from_asset(app, true, "");
    mark_pending_creation(app, HudElementKind::Text);
}

fn add_button(app: &mut EditorApp) {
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
fn mark_pending_creation(app: &mut EditorApp, kind: HudElementKind) {
    let ceiling = app
        .hud_elements
        .items
        .iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.id)
        .max();
    app.hud_editor.pending_creation = Some((kind, ceiling));
}

fn add_text_input(app: &mut EditorApp) {
    app.send_engine(json!({
        "cmd": "add_player_ui_text_input",
        "font_path": "",
    }));
    mark_pending_creation(app, HudElementKind::TextInput);
}

fn add_range(app: &mut EditorApp) {
    app.send_engine(json!({ "cmd": "add_player_ui_range" }));
    mark_pending_creation(app, HudElementKind::Range);
}

fn add_select(app: &mut EditorApp) {
    app.send_engine(json!({ "cmd": "add_player_ui_select" }));
    mark_pending_creation(app, HudElementKind::Select);
}

fn add_radio(app: &mut EditorApp) {
    app.send_engine(json!({ "cmd": "add_player_ui_radio_group" }));
    mark_pending_creation(app, HudElementKind::Radio);
}

fn add_image(app: &mut EditorApp) {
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

fn add_object(app: &mut EditorApp) {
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

fn asset_options(app: &EditorApp, is_font: bool) -> Vec<(String, String)> {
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

fn asset_selector(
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

fn texture_selector(ui: &mut egui::Ui, app: &mut EditorApp, element_id: u32) {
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

fn nested_modal(ui: &mut egui::Ui, app: &mut EditorApp) {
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
fn screen_elements(app: &EditorApp) -> Vec<HudElement> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;

    fn run_frame(ctx: &egui::Context, app: &mut EditorApp) {
        let _ = run_frame_with_height(ctx, app, 560.0);
    }

    fn run_frame_with_height(
        ctx: &egui::Context,
        app: &mut EditorApp,
        height: f32,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, height),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| show_in_window(ui, app));
        output.textures_delta.clear();
        output
    }

    fn text_bottom(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<f32> {
        shapes
            .iter()
            .find_map(|clipped| shape_text_bottom(&clipped.shape, needle))
    }

    fn shape_text_bottom(shape: &egui::Shape, needle: &str) -> Option<f32> {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text.contains(needle) => {
                Some(text.pos.y + text.galley.size().y)
            }
            egui::Shape::Vec(children) => children
                .iter()
                .find_map(|child| shape_text_bottom(child, needle)),
            _ => None,
        }
    }

    #[test]
    fn texture_picker_preserves_the_elements_current_texture() {
        let mut app = EditorApp::new(Cli::default());
        let element = HudElement {
            kind: HudElementKind::Object,
            id: 7,
            key: String::new(),
            script_rhai: String::new(),
            label: "Object".to_owned(),
            text_value: None,
            z_index: 0,
            locked: false,
            animation: HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: 0.0,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: 0.0,
            exit_animation_loop: false,
            fill_color: None,
            shape_type: String::new(),
            round: 0.0,
            background_color: None,
            transparency_background: 1.0,
            text_color: None,
            transparency_text: 1.0,
            hover_background_color: None,
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: None,
            border_color: None,
            border_weight: 0.0,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 0.0,
            padding_x: 0.0,
            padding_y: 0.0,
            placeholder: String::new(),
            max_length: 0,
            read_only: false,
            range_value: 0.0,
            range_min: 0.0,
            range_max: 0.0,
            range_step: 0.0,
            options: Vec::new(),
            selected_index: 0,
            texture_path: Some("textures/current.png".to_owned()),
            life_max_health: 0.0,
            life_current_health: 0.0,
            life_show_text: false,
            life_active: false,
            visible: true,
            transparency_fill: 1.0,
        };

        open_texture_picker(&mut app, &element);

        assert_eq!(app.hud_editor.image_draft, "textures/current.png");
        assert!(matches!(
            app.hud_editor.nested,
            Some(HudNested::AssignTexture(7))
        ));
    }

    #[test]
    fn open_texture_dialog_does_not_reset_the_selection_each_frame() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;
        app.hud_editor.screen_id = "main".to_owned();
        app.hud_editor.image_draft = "textures/chosen.png".to_owned();
        app.hud_editor.nested = Some(HudNested::AssignTexture(7));

        run_frame(&ctx, &mut app);
        run_frame(&ctx, &mut app);

        assert_eq!(app.hud_editor.image_draft, "textures/chosen.png");
    }

    #[test]
    fn big_modal_does_not_list_created_elements() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;
        app.hud_editor.screen_id = "main".to_owned();
        app.hud_editor.name_draft = "Main HUD".to_owned();
        app.hud_elements.items = (0..40)
            .map(|id| HudElement {
                kind: HudElementKind::Text,
                id,
                key: String::new(),
                script_rhai: String::new(),
                label: format!("Text {id}"),
                text_value: Some(rai_engine_core::i18n::TextValue::literal(format!(
                    "Text {id}"
                ))),
                z_index: id as i32,
                locked: false,
                animation: HudElementAnimation::None,
                animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                animation_delay: 0.0,
                animation_loop: false,
                exit_animation: HudElementAnimation::None,
                exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                exit_animation_delay: 0.0,
                exit_animation_loop: false,
                fill_color: None,
                shape_type: String::new(),
                round: 0.0,
                background_color: None,
                transparency_background: 1.0,
                text_color: None,
                transparency_text: 1.0,
                hover_background_color: None,
                pressed_background_color: None,
                hover_text_color: None,
                pressed_text_color: None,
                border_color: None,
                border_weight: 0.0,
                font_path: String::new(),
                font_name: String::new(),
                font_size: 0.0,
                padding_x: 0.0,
                padding_y: 0.0,
                placeholder: String::new(),
                max_length: 0,
                read_only: false,
                range_value: 0.0,
                range_min: 0.0,
                range_max: 0.0,
                range_step: 0.0,
                options: Vec::new(),
                selected_index: 0,
                texture_path: None,
                life_max_health: 0.0,
                life_current_health: 0.0,
                life_show_text: false,
                life_active: false,
                visible: true,
                transparency_fill: 1.0,
            })
            .collect();

        let output = run_frame_with_height(&ctx, &mut app, 300.0);

        // La modal grande ya no lista los elementos creados: con 40 en el
        // motor no pinta ninguno («Text 39» es el último) y el contenido
        // (nombre + zona de altas) cabe sin desbordar el alto del test.
        assert!(
            text_bottom(&output.shapes, "Text 39").is_none(),
            "la modal grande no debe listar elementos creados"
        );
        assert!(
            text_bottom(&output.shapes, "Add element").is_some(),
            "la zona de altas debe seguir pintándose"
        );
        assert!(
            app.hud_editor.content_height <= 300.0,
            "sin listas el contenido debe caber: {}",
            app.hud_editor.content_height
        );
    }

    #[test]
    fn add_button_sends_the_default_button_payload() {
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;

        add_button(&mut app);

        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["cmd"], "add_player_ui_button");
        assert_eq!(pending[0]["type"], "rect");
        assert_eq!(pending[0]["round"], 4.0);
        assert_eq!(pending[0]["backgroundColor"], "#171a24");
        assert_eq!(pending[0]["transparencyBackground"], 94.0);
        assert!(
            pending[0]["text"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        );
        assert_eq!(pending[0]["textColor"], "#f5f7ff");
        assert_eq!(pending[0]["transparencyText"], 100.0);
        assert_eq!(pending[0]["fontPath"], "");
        assert_eq!(pending[0]["borderColor"], "#4085eb");
        assert_eq!(pending[0]["borderWeight"], 1.4);
        // El alta deja el pendiente para la mini-modal y la grande SIGUE
        // ABIERTA (se pueden insertar varios seguidos), sin ningún comando
        // extra: el modo edición del motor sigue activo.
        assert!(app.hud_editor.open);
        assert_eq!(
            app.hud_editor.pending_creation,
            Some((HudElementKind::Button, None))
        );
    }

    #[test]
    fn creation_handlers_keep_the_big_modal_open_and_mark_the_pending_element() {
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;

        add_range(&mut app);

        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["cmd"], "add_player_ui_range");
        drop(pending);
        // La grande SIGUE ABIERTA tras el alta (varios seguidos sin reabrir).
        assert!(app.hud_editor.open);
        assert_eq!(
            app.hud_editor.pending_creation,
            Some((HudElementKind::Range, None))
        );

        // Objeto: activa el dibujo (ghost por puntas) con la grande abierta.
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;

        add_object(&mut app);

        assert!(app.hud_editor.open);
        assert!(app.hud_editor.object_draw_active);
        assert_eq!(
            app.hud_editor.pending_creation,
            Some((HudElementKind::Object, None))
        );
        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["cmd"], "set_player_ui_object_draw");
        assert_eq!(pending[0]["active"], true);
    }

    #[test]
    fn font_picker_preserves_the_elements_current_font() {
        let mut app = EditorApp::new(Cli::default());
        let element = HudElement {
            kind: HudElementKind::Text,
            id: 7,
            key: String::new(),
            script_rhai: String::new(),
            label: "Hola".to_owned(),
            text_value: None,
            z_index: 0,
            locked: false,
            animation: HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: 0.0,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: 0.0,
            exit_animation_loop: false,
            fill_color: None,
            shape_type: String::new(),
            round: 0.0,
            background_color: None,
            transparency_background: 1.0,
            text_color: None,
            transparency_text: 1.0,
            hover_background_color: None,
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: None,
            border_color: None,
            border_weight: 0.0,
            font_path: "fonts/current.ttf".to_owned(),
            font_name: "Current".to_owned(),
            font_size: 0.0,
            padding_x: 0.0,
            padding_y: 0.0,
            placeholder: String::new(),
            max_length: 0,
            read_only: false,
            range_value: 0.0,
            range_min: 0.0,
            range_max: 0.0,
            range_step: 0.0,
            options: Vec::new(),
            selected_index: 0,
            texture_path: None,
            life_max_health: 0.0,
            life_current_health: 0.0,
            life_show_text: false,
            life_active: false,
            visible: true,
            transparency_fill: 1.0,
        };

        open_font_picker(&mut app, &element);

        assert_eq!(app.hud_editor.font_draft, "fonts/current.ttf");
        assert!(matches!(
            app.hud_editor.nested,
            Some(HudNested::SelectFontFor(HudElementKind::Text, 7))
        ));
    }

    #[test]
    fn add_text_without_font_sends_default_font_path() {
        let mut app = EditorApp::new(Cli::default());

        add_text(&mut app);

        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["cmd"], "add_player_ui_text_box");
        assert_eq!(pending[0]["font_path"], "");
    }

    fn hud_element_for_pending(kind: HudElementKind, id: u32) -> HudElement {
        HudElement {
            kind,
            id,
            key: String::new(),
            script_rhai: String::new(),
            label: String::new(),
            text_value: None,
            z_index: 0,
            locked: false,
            animation: HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: 0.0,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: 0.0,
            exit_animation_loop: false,
            fill_color: None,
            shape_type: String::new(),
            round: 0.0,
            background_color: None,
            transparency_background: 1.0,
            text_color: None,
            transparency_text: 1.0,
            hover_background_color: None,
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: None,
            border_color: None,
            border_weight: 0.0,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 0.0,
            padding_x: 0.0,
            padding_y: 0.0,
            placeholder: String::new(),
            max_length: 0,
            read_only: false,
            range_value: 0.0,
            range_min: 0.0,
            range_max: 0.0,
            range_step: 0.0,
            options: Vec::new(),
            selected_index: 0,
            texture_path: None,
            life_max_health: 0.0,
            life_current_health: 0.0,
            life_show_text: false,
            life_active: false,
            visible: true,
            transparency_fill: 1.0,
        }
    }

    // La resolución por techo vive en `hud_editor::resolve_creation`
    // (testeada allí a nivel app, sin saltarse el gate de la ventana).

    #[test]
    fn object_draw_hint_follows_toggle_lifecycle() {
        let mut app = EditorApp::new(Cli::default());
        assert!(app.placement_hint.is_none());

        hud_editor::toggle_draw(&mut app, true);
        assert!(app.placement_hint.is_some());
        assert!(app.placement_hint.as_deref().unwrap().contains("[Ctrl]"));

        app.handle_engine_event(&json!({ "event": "player_ui_object_added", "id": 3 }));
        assert!(app.placement_hint.is_none());
        assert!(!app.hud_editor.object_draw_active);
    }

    fn run_main_frame(ctx: &egui::Context, app: &mut EditorApp) {
        // El host resuelve el alta por frame ANTES de crear la ventana; el
        // test hace lo mismo y luego pinta el contenido nativo.
        hud_editor::resolve_creation(app);
        // La mini es hoy ventana nativa: su contenido corre en su propio
        // ctx vía `show_element_mini_in_window` (el test lo ejerce directo).
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, 560.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| show_element_mini_in_window(ui, app));
        output.textures_delta.clear();
    }

    fn run_mini_frame(ctx: &egui::Context, app: &mut EditorApp, height: f32) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, height),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| show_element_mini_in_window(ui, app));
        output.textures_delta.clear();
    }

    #[test]
    fn mini_measured_height_matches_content_regardless_of_initial_window_height() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        app.hud_elements.items = vec![hud_element_for_pending(HudElementKind::Button, 9)];
        app.hud_editor.mini_element = Some((HudElementKind::Button, 9));

        // Primer pintado: la ventana nace a 480px (ELEMENT_CONFIG_HEIGHT).
        run_mini_frame(&ctx, &mut app, 480.0);
        let at_initial = app.hud_editor.mini_content_height;
        // La ventana dinámica se ceñiría a esa medida: repintar con el alto
        // ya ceñido debe medir lo mismo (sin hueco vacío ni recorte).
        run_mini_frame(&ctx, &mut app, at_initial);
        let fitted = app.hud_editor.mini_content_height;
        // Y partiendo de una ventana alta, la medida no depende del alto
        // heredado en el primer frame.
        run_mini_frame(&ctx, &mut app, 900.0);
        let at_tall = app.hud_editor.mini_content_height;

        assert!(at_initial.is_finite() && at_initial > 120.0);
        assert!(
            (at_initial - fitted).abs() < 1.0,
            "la medida ceñida debe ser estable: {at_initial} vs {fitted}"
        );
        assert!(
            (at_initial - at_tall).abs() < 1.0,
            "la medida no debe depender del alto inicial: {at_initial} vs {at_tall}"
        );
    }

    #[test]
    fn right_click_on_text_paints_its_mini_card() {
        // Cadena completa del clic derecho sobre una caja de texto: la lista
        // del motor (con la caja ya presente, como emite el alta al crearla)
        // + el evento `text`/`id` abren la mini, y la búsqueda por (kind,id)
        // en `screen_elements` encuentra la caja: la tarjeta se pinta y se
        // mide (cabecera + Texto + Fuente + color + Font size/zIndex). Sin
        // la caja en la lista, la ventana nace pero el cuerpo no se pinta
        // (alto medido a cero): ese era el bug de la mini vacía.
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.scope = "player".to_string();
        app.hud_editor.screen_id = "main".to_string();
        app.hud_elements = crate::editor::hud_editor::HudElements::from_event(&json!({
            "scope": "player",
            "screen_id": "main",
            "boxes": [{
                "id": 5,
                "font_path": "",
                "font_name": "",
                "text": {"kind": "literal", "value": "Hola"},
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "font_size": 30.0,
                "z_index": 1,
                "locked": false
            }],
            "buttons": []
        }));

        app.handle_engine_event(&json!({
            "event": "player_ui_element_right_clicked",
            "element_kind": "text",
            "id": 5,
        }));
        assert_eq!(app.hud_editor.mini_element, Some((HudElementKind::Text, 5)));

        run_mini_frame(&ctx, &mut app, 480.0);
        let painted = app.hud_editor.mini_content_height;
        assert!(
            painted > 200.0,
            "la tarjeta de texto debe pintarse y medirse, no quedar vacía: {painted}"
        );
        // Repintar a la altura ya ceñida mide lo mismo (sin hueco ni recorte).
        run_mini_frame(&ctx, &mut app, painted);
        let fitted = app.hud_editor.mini_content_height;
        assert!(
            (painted - fitted).abs() < 1.0,
            "la medida ceñida debe ser estable: {painted} vs {fitted}"
        );
    }

    #[test]
    fn mini_modal_resolves_the_pending_creation_against_the_engine_list() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.pending_creation = Some((HudElementKind::Button, Some(3)));
        app.hud_elements.items = vec![
            hud_element_for_pending(HudElementKind::Button, 3),
            hud_element_for_pending(HudElementKind::Button, 9),
        ];

        run_main_frame(&ctx, &mut app);

        assert_eq!(app.hud_editor.pending_creation, None);
        assert_eq!(
            app.hud_editor.mini_element,
            Some((HudElementKind::Button, 9))
        );
    }

    #[test]
    fn mini_modal_opens_for_an_object_once_its_polygon_lands_in_the_list() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        // Dibujo aún activo al llegar la lista con el alta: la resolución
        // manda y la mini abre al completar el polígono, no al activar.
        app.hud_editor.pending_creation = Some((HudElementKind::Object, Some(1)));
        app.hud_editor.object_draw_active = true;
        app.hud_elements.items = vec![hud_element_for_pending(HudElementKind::Object, 2)];

        run_main_frame(&ctx, &mut app);

        assert_eq!(
            app.hud_editor.mini_element,
            Some((HudElementKind::Object, 2))
        );
        assert_eq!(app.hud_editor.pending_creation, None);
    }

    #[test]
    fn cancelling_the_object_draw_aborts_the_creation_without_a_mini_modal() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        // Esc en el viewport: el motor cancela y el evento apaga el dibujo
        // en el editor sin que la lista traiga ningún alta nueva.
        app.hud_editor.pending_creation = Some((HudElementKind::Object, Some(1)));
        app.hud_editor.object_draw_active = false;
        app.hud_elements.items = vec![hud_element_for_pending(HudElementKind::Object, 1)];

        run_main_frame(&ctx, &mut app);

        assert_eq!(app.hud_editor.pending_creation, None);
        assert_eq!(app.hud_editor.mini_element, None);
        // Cancelar el dibujo NO sale de edición (salida solo por ESC): ningún
        // comando de salida de edición debe haberse enviado.
        let pending = app.pending_engine.borrow();
        assert!(
            pending
                .iter()
                .all(|command| !(command["cmd"] == "set_player_ui_edit_mode"
                    && command["active"] == false)),
            "cancelar el dibujo no debe salir de edición: {pending:?}"
        );
    }

    #[test]
    fn compact_hud_body_reports_content_height_instead_of_fixed_window_height() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;
        app.hud_editor.screen_id = "main".to_owned();
        app.hud_editor.name_draft = "Main HUD".to_owned();

        run_frame(&ctx, &mut app);

        assert!(app.hud_editor.content_height.is_finite());
        assert!(app.hud_editor.content_height > 120.0);
        // Medida del contenido (la zona de altas va primero), no el alto
        // fijo de la ventana de 560 px del test.
        assert!((app.hud_editor.content_height - 560.0).abs() > 1.0);
    }

    #[test]
    fn animation_dropdown_change_requests_immediate_edit_preview() {
        let enter =
            animation_change_props("animation", "enter", HudElementAnimation::SlideInFromBottom);
        assert_eq!(enter["animation"], "slide_in_from_bottom");
        assert_eq!(enter["preview_animation"], "enter");

        let exit = animation_change_props("exit_animation", "exit", HudElementAnimation::FadeOut);
        assert_eq!(exit["exit_animation"], "fade_out");
        assert_eq!(exit["preview_animation"], "exit");

        // Elegir "None" también se envía (limpia cualquier preview activo),
        // pero sin animación que reproducir.
        let none = animation_change_props("animation", "enter", HudElementAnimation::None);
        assert_eq!(none["animation"], "none");
        assert_eq!(none["preview_animation"], "enter");
    }
}
