use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::HudElementAnimation;
use serde_json::Value;

use super::types::{HudElement, HudElementKind, HudElements};

fn number(value: Option<&Value>) -> u32 {
    value.and_then(Value::as_u64).unwrap_or(0) as u32
}

fn integer(value: Option<&Value>) -> i32 {
    value.and_then(Value::as_i64).unwrap_or(0) as i32
}

fn text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn text_value(value: Option<&Value>) -> Option<TextValue> {
    serde_json::from_value(value?.clone()).ok()
}

fn bool_value(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(false)
}

/// Visibilidad persistida del elemento (los list-items de bot�n/comunes/barra
/// la emiten siempre; ausente = visible, como en el motor).
fn visible_value(entry: &Value) -> bool {
    entry
        .get("visible")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// Campo num�rico obligatorio de la lista HUD: el motor del mismo build lo
/// emite siempre; su ausencia es un defecto del contrato, no un caso a rescatar.
fn float_required(value: Option<&Value>) -> f32 {
    value
        .and_then(Value::as_f64)
        .map(|value| value as f32)
        .expect("la lista HUD del motor siempre incluye los campos de estilo del build actual")
}

/// Animaci�n persistida de la entrada (`"animation"`, `"none"` si
/// ausente/desconocida; legacy compatible: el campo �nico pasa a ser la de
/// entrada).
fn animation_of(entry: &Value) -> HudElementAnimation {
    entry
        .get("animation")
        .and_then(Value::as_str)
        .and_then(HudElementAnimation::parse)
        .unwrap_or_default()
}

/// Animaci�n persistida de salida (`"exit_animation"`, `"none"` si ausente).
fn exit_animation_of(entry: &Value) -> HudElementAnimation {
    entry
        .get("exit_animation")
        .and_then(Value::as_str)
        .and_then(HudElementAnimation::parse)
        .unwrap_or_default()
}

/// Campo num�rico opcional con fallback (animaci�n en listas de tipos sin
/// animaci�n o eventos de tests sin el campo).
fn float_or(value: Option<&Value>, fallback: f32) -> f32 {
    value
        .and_then(Value::as_f64)
        .map(|value| value as f32)
        .filter(|value| value.is_finite())
        .unwrap_or(fallback)
}

fn text_required(value: Option<&Value>) -> String {
    let value = text(value);
    if value.is_empty() {
        panic!("la lista HUD del motor siempre incluye shape_type del build actual");
    }
    value
}

fn color(value: Option<&Value>) -> Option<[f32; 4]> {
    let values = value?.as_array()?;
    let floats: Vec<f32> = values
        .iter()
        .filter_map(Value::as_f64)
        .map(|value| value as f32)
        .collect();
    <[f32; 4]>::try_from(floats).ok()
}

fn color_required(value: Option<&Value>) -> [f32; 4] {
    color(value).expect("la lista HUD del motor siempre incluye los colores del build actual")
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_text_inputs(entries: &[Value]) -> Vec<HudElement> {
    entries
        .iter()
        .map(|entry| {
            let text_value = text_value(entry.get("text"));
            HudElement {
                kind: HudElementKind::TextInput,
                id: number(entry.get("id")),
                key: text(entry.get("key")),
                script_rhai: String::new(),
                label: text_value
                    .as_ref()
                    .map(|text| text.source_text().to_string())
                    .unwrap_or_default(),
                text_value,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                animation: animation_of(entry),
                animation_duration: float_or(
                    entry.get("animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                animation_delay: float_or(entry.get("animation_delay"), 0.0),
                animation_loop: bool_value(entry.get("animation_loop")),
                exit_animation: exit_animation_of(entry),
                exit_animation_duration: float_or(
                    entry.get("exit_animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
                exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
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
                font_path: text(entry.get("font_path")),
                font_name: text(entry.get("font_name")),
                font_size: float_required(entry.get("font_size")),
                padding_x: float_required(entry.get("padding_x")),
                padding_y: float_required(entry.get("padding_y")),
                placeholder: text(entry.get("placeholder")),
                max_length: number(entry.get("max_length")),
                read_only: bool_value(entry.get("read_only")),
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
                visible: visible_value(entry),
                transparency_fill: 1.0,
            }
        })
        .collect()
}

fn parse_ranges(entries: &[Value]) -> Vec<HudElement> {
    entries
        .iter()
        .map(|entry| HudElement {
            kind: HudElementKind::Range,
            id: number(entry.get("id")),
            key: text(entry.get("key")),
            script_rhai: String::new(),
            label: String::new(),
            text_value: None,
            z_index: integer(entry.get("z_index")),
            locked: bool_value(entry.get("locked")),
            animation: animation_of(entry),
            animation_duration: float_or(
                entry.get("animation_duration"),
                rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            ),
            animation_delay: float_or(entry.get("animation_delay"), 0.0),
            animation_loop: bool_value(entry.get("animation_loop")),
            exit_animation: exit_animation_of(entry),
            exit_animation_duration: float_or(
                entry.get("exit_animation_duration"),
                rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            ),
            exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
            exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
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
            range_value: float_required(entry.get("value")),
            range_min: float_required(entry.get("min")),
            range_max: float_required(entry.get("max")),
            range_step: float_required(entry.get("step")),
            options: Vec::new(),
            selected_index: 0,
            texture_path: None,
            life_max_health: 0.0,
            life_current_health: 0.0,
            life_show_text: false,
            life_active: false,
            visible: visible_value(entry),
            transparency_fill: 1.0,
        })
        .collect()
}

fn parse_selects(entries: &[Value]) -> Vec<HudElement> {
    entries
        .iter()
        .map(|entry| {
            let options = string_list(entry.get("options"));
            HudElement {
                kind: HudElementKind::Select,
                id: number(entry.get("id")),
                key: text(entry.get("key")),
                script_rhai: String::new(),
                label: options
                    .get(number(entry.get("selected")) as usize)
                    .cloned()
                    .unwrap_or_default(),
                text_value: None,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                animation: animation_of(entry),
                animation_duration: float_or(
                    entry.get("animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                animation_delay: float_or(entry.get("animation_delay"), 0.0),
                animation_loop: bool_value(entry.get("animation_loop")),
                exit_animation: exit_animation_of(entry),
                exit_animation_duration: float_or(
                    entry.get("exit_animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
                exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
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
                font_path: text(entry.get("font_path")),
                font_name: text(entry.get("font_name")),
                font_size: float_required(entry.get("font_size")),
                padding_x: float_required(entry.get("padding_x")),
                padding_y: float_required(entry.get("padding_y")),
                placeholder: String::new(),
                max_length: 0,
                read_only: false,
                range_value: 0.0,
                range_min: 0.0,
                range_max: 0.0,
                range_step: 0.0,
                options: options.clone(),
                selected_index: number(entry.get("selected")) as usize,
                texture_path: None,
                life_max_health: 0.0,
                life_current_health: 0.0,
                life_show_text: false,
                life_active: false,
                visible: visible_value(entry),
                transparency_fill: 1.0,
            }
        })
        .collect()
}

fn parse_radios(entries: &[Value]) -> Vec<HudElement> {
    entries
        .iter()
        .map(|entry| {
            let options = string_list(entry.get("options"));
            HudElement {
                kind: HudElementKind::Radio,
                id: number(entry.get("id")),
                key: text(entry.get("key")),
                script_rhai: String::new(),
                label: options
                    .get(number(entry.get("selected")) as usize)
                    .cloned()
                    .unwrap_or_default(),
                text_value: None,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                animation: animation_of(entry),
                animation_duration: float_or(
                    entry.get("animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                animation_delay: float_or(entry.get("animation_delay"), 0.0),
                animation_loop: bool_value(entry.get("animation_loop")),
                exit_animation: exit_animation_of(entry),
                exit_animation_duration: float_or(
                    entry.get("exit_animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
                exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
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
                font_path: text(entry.get("font_path")),
                font_name: text(entry.get("font_name")),
                font_size: float_required(entry.get("font_size")),
                padding_x: float_required(entry.get("padding_x")),
                padding_y: float_required(entry.get("padding_y")),
                placeholder: String::new(),
                max_length: 0,
                read_only: false,
                range_value: 0.0,
                range_min: 0.0,
                range_max: 0.0,
                range_step: 0.0,
                options: options.clone(),
                selected_index: number(entry.get("selected")) as usize,
                texture_path: None,
                life_max_health: 0.0,
                life_current_health: 0.0,
                life_show_text: false,
                life_active: false,
                visible: visible_value(entry),
                transparency_fill: 1.0,
            }
        })
        .collect()
}

fn parse_life_bars(entries: &[Value]) -> Vec<HudElement> {
    entries
        .iter()
        .map(|entry| HudElement {
            kind: HudElementKind::LifeBar,
            id: number(entry.get("id")),
            key: text(entry.get("key")),
            script_rhai: text(entry.get("script_rhai")),
            label: text(entry.get("key")),
            text_value: None,
            z_index: integer(entry.get("z_index")),
            locked: bool_value(entry.get("locked")),
            animation: animation_of(entry),
            animation_duration: float_or(
                entry.get("animation_duration"),
                rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            ),
            animation_delay: float_or(entry.get("animation_delay"), 0.0),
            animation_loop: bool_value(entry.get("animation_loop")),
            exit_animation: exit_animation_of(entry),
            exit_animation_duration: float_or(
                entry.get("exit_animation_duration"),
                rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            ),
            exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
            exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
            fill_color: Some(color_required(entry.get("fill_color"))),
            shape_type: String::new(),
            round: float_required(entry.get("round")),
            background_color: Some(color_required(entry.get("background_color"))),
            transparency_background: float_required(entry.get("transparency_background")),
            text_color: Some(color_required(entry.get("text_color"))),
            transparency_text: float_required(entry.get("transparency_text")),
            hover_background_color: None,
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: None,
            border_color: Some(color_required(entry.get("border_color"))),
            border_weight: float_required(entry.get("border_weight")),
            font_path: text(entry.get("font_path")),
            font_name: text(entry.get("font_name")),
            font_size: float_required(entry.get("font_size")),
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
            life_max_health: float_required(entry.get("max_health")),
            life_current_health: float_required(entry.get("current_health")),
            life_show_text: bool_value(entry.get("show_text")),
            life_active: bool_value(entry.get("active")),
            transparency_fill: float_required(entry.get("transparency_fill")),
            visible: visible_value(entry),
        })
        .collect()
}

impl HudElements {
    /// Parsea el evento `player_ui_text_boxes_list` del motor.
    pub fn from_event(event: &Value) -> Self {
        let list = |key: &str| {
            event
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let mut items = Vec::new();

        for entry in list("boxes") {
            let text_value = text_value(entry.get("text"));
            items.push(HudElement {
                kind: HudElementKind::Text,
                id: number(entry.get("id")),
                key: String::new(),
                script_rhai: String::new(),
                label: text_value
                    .as_ref()
                    .map(|text| text.source_text().to_string())
                    .unwrap_or_default(),
                text_value,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                animation: animation_of(&entry),
                animation_duration: float_or(
                    entry.get("animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                animation_delay: float_or(entry.get("animation_delay"), 0.0),
                animation_loop: bool_value(entry.get("animation_loop")),
                exit_animation: exit_animation_of(&entry),
                exit_animation_duration: float_or(
                    entry.get("exit_animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
                exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
                fill_color: None,
                shape_type: String::new(),
                round: 0.0,
                background_color: None,
                transparency_background: 1.0,
                text_color: Some(color_required(entry.get("text_color"))),
                transparency_text: 1.0,
                hover_background_color: None,
                pressed_background_color: None,
                hover_text_color: None,
                pressed_text_color: None,
                border_color: None,
                border_weight: 0.0,
                font_path: text(entry.get("font_path")),
                font_name: text(entry.get("font_name")),
                font_size: float_required(entry.get("font_size")),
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
                visible: visible_value(&entry),
                transparency_fill: 1.0,
            });
        }
        for entry in list("buttons") {
            let text_value = text_value(entry.get("text"));
            items.push(HudElement {
                kind: HudElementKind::Button,
                id: number(entry.get("id")),
                key: text(entry.get("key")),
                script_rhai: text(entry.get("script_rhai")),
                label: text_value
                    .as_ref()
                    .map(|text| text.source_text().to_string())
                    .unwrap_or_default(),
                text_value,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                animation: animation_of(&entry),
                animation_duration: float_or(
                    entry.get("animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                animation_delay: float_or(entry.get("animation_delay"), 0.0),
                animation_loop: bool_value(entry.get("animation_loop")),
                exit_animation: exit_animation_of(&entry),
                exit_animation_duration: float_or(
                    entry.get("exit_animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
                exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
                fill_color: None,
                shape_type: text_required(entry.get("shape_type")),
                round: float_required(entry.get("round")),
                background_color: Some(color_required(entry.get("background_color"))),
                transparency_background: float_required(entry.get("transparency_background")),
                text_color: Some(color_required(entry.get("text_color"))),
                transparency_text: float_required(entry.get("transparency_text")),
                hover_background_color: color(entry.get("hover_background_color")),
                pressed_background_color: color(entry.get("pressed_background_color")),
                hover_text_color: color(entry.get("hover_text_color")),
                pressed_text_color: color(entry.get("pressed_text_color")),
                border_color: Some(color_required(entry.get("border_color"))),
                border_weight: float_required(entry.get("border_weight")),
                font_path: text(entry.get("font_path")),
                font_name: text(entry.get("font_name")),
                font_size: float_required(entry.get("font_size")),
                padding_x: float_required(entry.get("padding_x")),
                padding_y: float_required(entry.get("padding_y")),
                placeholder: String::new(),
                max_length: 0,
                read_only: false,
                range_value: 0.0,
                range_min: 0.0,
                range_max: 0.0,
                range_step: 0.0,
                options: Vec::new(),
                selected_index: 0,
                texture_path: entry
                    .get("texture_path")
                    .and_then(Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(str::to_string),
                life_max_health: 0.0,
                life_current_health: 0.0,
                life_show_text: false,
                life_active: false,
                visible: true,
                transparency_fill: 1.0,
            });
        }
        for entry in list("images") {
            items.push(HudElement {
                kind: HudElementKind::Image,
                id: number(entry.get("id")),
                key: String::new(),
                script_rhai: String::new(),
                label: text(entry.get("image_name")),
                text_value: None,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                animation: animation_of(&entry),
                animation_duration: float_or(
                    entry.get("animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                animation_delay: float_or(entry.get("animation_delay"), 0.0),
                animation_loop: bool_value(entry.get("animation_loop")),
                exit_animation: exit_animation_of(&entry),
                exit_animation_duration: float_or(
                    entry.get("exit_animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
                exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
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
            });
        }
        for entry in list("objects") {
            let id = number(entry.get("id"));
            items.push(HudElement {
                kind: HudElementKind::Object,
                id,
                key: String::new(),
                script_rhai: String::new(),
                label: format!(
                    "{} #{}",
                    if text(entry.get("texture_name")).is_empty() {
                        "Object".to_string()
                    } else {
                        text(entry.get("texture_name"))
                    },
                    id
                ),
                text_value: None,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                animation: animation_of(&entry),
                animation_duration: float_or(
                    entry.get("animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                animation_delay: float_or(entry.get("animation_delay"), 0.0),
                animation_loop: bool_value(entry.get("animation_loop")),
                exit_animation: exit_animation_of(&entry),
                exit_animation_duration: float_or(
                    entry.get("exit_animation_duration"),
                    rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                ),
                exit_animation_delay: float_or(entry.get("exit_animation_delay"), 0.0),
                exit_animation_loop: bool_value(entry.get("exit_animation_loop")),
                fill_color: color(entry.get("fill_color")),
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
                texture_path: entry
                    .get("texture_path")
                    .and_then(Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(str::to_string),
                life_max_health: 0.0,
                life_current_health: 0.0,
                life_show_text: false,
                life_active: false,
                visible: visible_value(&entry),
                transparency_fill: 1.0,
            });
        }
        items.extend(parse_text_inputs(&list("text_inputs")));
        items.extend(parse_ranges(&list("ranges")));
        items.extend(parse_selects(&list("selects")));
        items.extend(parse_radios(&list("radios")));
        items.extend(parse_life_bars(&list("life_bars")));

        Self {
            scope: text(event.get("scope")),
            screen_id: text(event.get("screen_id")),
            items,
        }
    }
}
