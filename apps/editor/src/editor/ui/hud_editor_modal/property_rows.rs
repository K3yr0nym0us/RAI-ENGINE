use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::hud_editor::{self, HudElement, HudNested};
use crate::editor::i18n::tr;
use crate::editor::theme;
use rai_engine_core::player_ui::{
    ANIMATION_DELAY_RANGE, ANIMATION_DURATION_RANGE, BUTTON_FONT_SIZE_RANGE, HudElementAnimation,
};

use super::super::components as ui_kit;

pub(super) fn z_index_input(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement) {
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

pub(super) fn open_font_picker(app: &mut EditorApp, element: &HudElement) {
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
pub(super) fn effective_color(color: [f32; 4], transparency: f32) -> [f32; 4] {
    [
        color[0],
        color[1],
        color[2],
        (color[3] * transparency.clamp(0.0, 1.0)).clamp(0.0, 1.0),
    ]
}

pub(super) fn animation_label(locale: Locale, animation: HudElementAnimation) -> String {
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

pub(super) fn single_prop(key: &'static str, value: serde_json::Value) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert(key.to_string(), value);
    serde_json::Value::Object(map)
}

/// Props de un cambio de dropdown de animación: el campo persistido y la
/// petición de preview inmediato en edición para la dirección elegida.
pub(super) fn animation_change_props(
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
pub(super) fn animation_picker(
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

pub(super) fn shape_label(locale: Locale, shape_type: &str) -> String {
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
pub(super) fn metric_number_input(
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
pub(super) fn state_color_cell(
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
pub(super) fn options_editor(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    locale: Locale,
) {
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

pub(super) fn range_rows(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    locale: Locale,
) {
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
pub(super) fn life_bar_rows(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    element: &HudElement,
    locale: Locale,
) {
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

pub(super) fn open_texture_picker(app: &mut EditorApp, element: &HudElement) {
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
pub(super) const MINI_SECTION_GAP: f32 = 6.0;

/// Etiqueta de campo de la mini-modal: el `tiny` del catálogo (9.5px) se
/// quedaba pequeño en la ventana de 420px; mismo color atenuado a 12px,
/// con el tamaño escrito una sola vez aquí. Solo mini (la grande usa
/// `caption` y no se toca).
pub(super) fn mini_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(12.0)
            .color(theme::TEXT_MUTED),
    );
}
