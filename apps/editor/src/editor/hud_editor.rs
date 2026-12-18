//! Estado del editor de HUD (pantallas Player UI) en ventana nativa.
//!
//! Los elementos se leen del evento `player_ui_text_boxes_list` del motor y
//! todas las acciones se envían como comandos del motor desde Rust.

use std::collections::HashMap;

use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::HudElementAnimation;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::ui::components::NumberDraft;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HudElementKind {
    Text,
    Button,
    Image,
    Object,
    TextInput,
    Range,
    Select,
    Radio,
    LifeBar,
}

impl HudElementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Button => "button",
            Self::Image => "image",
            Self::Object => "object",
            Self::TextInput => "text_input",
            Self::Range => "range",
            Self::Select => "select",
            Self::Radio => "radio",
            Self::LifeBar => "life_bar",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HudElement {
    pub kind: HudElementKind,
    pub id: u32,
    /// Clave estable para scripts de menú (botones).
    pub key: String,
    /// Script Rhai opcional del botón (`on_click`).
    pub script_rhai: String,
    pub label: String,
    pub text_value: Option<TextValue>,
    pub z_index: i32,
    pub locked: bool,
    pub fill_color: Option<[f32; 4]>,
    /// Solo botones: forma (`rect`/`circle`/`diamond`/`triangle`).
    pub shape_type: String,
    /// Solo botones: radio de esquina en píxeles (`0..=64`).
    pub round: f32,
    /// Solo botones: color de fondo RGBA tal como lo persiste el motor.
    pub background_color: Option<[f32; 4]>,
    /// Solo botones: opacidad del fondo (`0..=1`), multiplicada en render.
    pub transparency_background: f32,
    /// Botones y cajas de texto: color del texto RGBA persistido.
    pub text_color: Option<[f32; 4]>,
    /// Solo botones: opacidad del texto (`0..=1`); la caja de texto no tiene
    /// transparencia (manda el alfa de `text_color`).
    pub transparency_text: f32,
    /// Solo botones: fondo en hover (`None` = sin estado, hereda la base).
    /// RGBA tal cual, sin multiplicar por `transparency_background`.
    pub hover_background_color: Option<[f32; 4]>,
    /// Solo botones: fondo al activar.
    pub pressed_background_color: Option<[f32; 4]>,
    /// Solo botones: texto en hover.
    pub hover_text_color: Option<[f32; 4]>,
    /// Solo botones: texto al activar.
    pub pressed_text_color: Option<[f32; 4]>,
    /// Solo botones: color del borde RGBA.
    pub border_color: Option<[f32; 4]>,
    /// Solo botones: grosor del borde en píxeles (`0..=8` en la UI; 0 = sin borde).
    pub border_weight: f32,
    /// Textos y botones: ruta y nombre de la fuente registrada.
    pub font_path: String,
    pub font_name: String,
    /// Botones, elementos comunes con texto y cajas de texto: tamaño (px a
    /// 1080p) persistido. Los paddings (horizontal/vertical, px a 1080p) son
    /// solo de botones y comunes; la caja de texto no tiene padding.
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    /// Solo text input: placeholder, máximo (`0` = sin límite) y solo lectura.
    pub placeholder: String,
    pub max_length: u32,
    pub read_only: bool,
    /// Solo range: valor/min/max/paso persistidos.
    pub range_value: f32,
    pub range_min: f32,
    pub range_max: f32,
    pub range_step: f32,
    /// Solo select/radio: opciones de texto e índice seleccionado.
    pub options: Vec<String>,
    pub selected_index: usize,
    pub texture_path: Option<String>,
    /// Animación de entrada (antes único campo `animation`; todos los tipos
    /// de elemento la soportan).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    /// Animación de salida (al ocultarse/desaparecer).
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
    /// Solo life bar: vida máxima/actual persistidas y texto numérico visible.
    /// El relleno usa `fill_color` (compartido con Object) y su opacidad va en
    /// `transparency_fill`; fondo/texto/borde reusan los campos de botón.
    pub life_max_health: f32,
    pub life_current_health: f32,
    pub life_show_text: bool,
    /// Solo life bar: barra activa de su pantalla (la que recibe el daño).
    pub life_active: bool,
    pub transparency_fill: f32,
    /// Visibilidad en play del elemento (botones y comunes la persisten; los
    /// tipos sin flag en el motor parsean como `true`). En edición todo se
    /// muestra igual.
    pub visible: bool,
}

/// Submodal abierto sobre el editor de HUD.
#[derive(Debug, Clone)]
pub enum HudNested {
    SelectFont,
    /// Cambiar la fuente de un elemento con texto existente (kind, id).
    SelectFontFor(HudElementKind, u32),
    AddImage,
    AssignTexture(u32),
    ConfirmDelete(HudElementKind, u32, String),
}

/// Estado de la ventana nativa del editor de HUD.
#[derive(Debug, Clone, Default)]
pub struct HudEditorState {
    pub open: bool,
    /// `player` (HUD) o `menu` (UI Menu).
    pub scope: String,
    pub screen_id: String,
    pub name_draft: String,
    pub editing_name: bool,
    pub nested: Option<HudNested>,
    pub font_draft: String,
    pub image_draft: String,
    /// Tarjetas de elemento abiertas por el flujo de la mini-modal
    /// (`(kind, id)`, al llegar por clic derecho o por alta); la modal
    /// grande ya no lista elementos ni lee este conjunto.
    pub open_cards: std::collections::HashSet<(HudElementKind, u32)>,
    /// Texto en edición dentro de la modal (`(kind, id, campo)`): el borrador
    /// vive aquí, no en el valor del motor, para no perder el cursor.
    pub text_drafts: HashMap<(HudElementKind, u32, &'static str), String>,
    /// Campos de texto enfocados en el frame anterior (para no pisar el
    /// borrador mientras se teclea; el id compuesto de egui no se compara
    /// por string de forma fiable).
    pub text_focused: std::collections::HashSet<(HudElementKind, u32, &'static str)>,
    /// Borrador de opciones en edición (`(kind, id)`) y paso de edición.
    pub options_drafts: HashMap<(HudElementKind, u32), Vec<String>>,
    pub option_edit_index: Option<((HudElementKind, u32), usize)>,
    /// Borradores numéricos de range (min/max/paso, por campo).
    pub range_drafts: HashMap<(u32, &'static str), NumberDraft>,
    /// Borradores numéricos persistidos de métricas HUD (padding_x,
    /// padding_y, border_weight) por `(id, campo)`.
    pub metric_drafts: HashMap<(u32, &'static str), NumberDraft>,
    /// Elemento recién creado cuya mini-modal de configuración se pide al
    /// llegar en la lista del motor (`(kind, techo de id al crear)`).
    pub pending_creation: Option<(HudElementKind, Option<u32>)>,
    /// Elemento recién creado cuya mini-modal flotante muestra su tarjeta
    /// de configuración en la ventana principal (`(kind, id)`).
    pub mini_element: Option<(HudElementKind, u32)>,
    /// Alto medido del cuerpo de la mini-modal nativa (ajuste dinámico).
    pub mini_content_height: f32,
    /// Espejo del modo edición del motor (`player_ui_edit_active`, la señal
    /// que gobierna la grilla): `true` desde `begin_edit` hasta `end_edit`
    /// o un reset global (parada/cambio de escena/carga). NO sigue a la
    /// apertura de ventanas: cerrar la grande o la mini no lo toca.
    pub engine_edit_active: bool,
    pub object_draw_active: bool,
    /// Alto medido del cuerpo; la ventana nativa lo usa para ajustarse al contenido.
    pub content_height: f32,
    /// Borradores de z-index para no perder ediciones mientras llega el motor.
    pub z_drafts: HashMap<u32, NumberDraft>,
}

/// Lista de elementos del motor para la pantalla que se está editando
/// (última emisión recibida; los consumidores de la pantalla en edición
/// la leen directamente).
#[derive(Debug, Clone, Default)]
pub struct HudElements {
    pub scope: String,
    pub screen_id: String,
    pub items: Vec<HudElement>,
}

/// Caché de listas del motor por pantalla (`(scope, screen_id)`): cada
/// emisión reemplaza SOLO el slot de su pantalla (la lista del motor es
/// autoritativa por pantalla, sin fusionar). Así, emitir la lista de un
/// menú en edición no expulsa la de la pantalla Player activa, que es la
/// que leen los subs «Belt»/«Life» del sidebar.
pub type HudElementsByScreen = HashMap<(String, String), HudElements>;

/// Guarda una emisión en su slot por pantalla. Sin scope/screen_id no hay
/// clave fiable (la última emisión sigue en `hud_elements` para los
/// consumidores de la pantalla en edición, que toleran el vacío).
pub fn store_hud_elements(by_screen: &mut HudElementsByScreen, elements: &HudElements) {
    if elements.scope.is_empty() || elements.screen_id.is_empty() {
        return;
    }
    by_screen.insert(
        (elements.scope.clone(), elements.screen_id.clone()),
        elements.clone(),
    );
}

/// Entrada de la pantalla Player activa para «Belt»/«Life»: la última
/// emisión si es justo esa pantalla; si no, su slot en la caché por
/// pantalla (p. ej. mientras se edita un menú). `None` si la activa aún
/// no tiene lista (caption honesto de mismatch en el sidebar).
pub fn resolve_active_player_hud_elements<'a>(
    ui_screens: &crate::editor::ui_screens::UiScreenLists,
    latest: &'a HudElements,
    by_screen: &'a HudElementsByScreen,
) -> Option<&'a HudElements> {
    let active_id = ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .map(|screen| screen.id.as_str())?;
    if latest.scope == "player" && latest.screen_id == active_id {
        return Some(latest);
    }
    by_screen.get(&(String::from("player"), active_id.to_string()))
}

/// Atajo sobre el estado de la app: lista cacheada de la pantalla Player
/// activa (ver [`resolve_active_player_hud_elements`]).
pub fn active_player_hud_elements(app: &EditorApp) -> Option<&HudElements> {
    resolve_active_player_hud_elements(
        &app.ui_screens,
        &app.hud_elements,
        &app.hud_elements_by_screen,
    )
}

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

/// Visibilidad persistida del elemento (los list-items de botón/comunes/barra
/// la emiten siempre; ausente = visible, como en el motor).
fn visible_value(entry: &Value) -> bool {
    entry
        .get("visible")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// Campo numérico obligatorio de la lista HUD: el motor del mismo build lo
/// emite siempre; su ausencia es un defecto del contrato, no un caso a rescatar.
fn float_required(value: Option<&Value>) -> f32 {
    value
        .and_then(Value::as_f64)
        .map(|value| value as f32)
        .expect("la lista HUD del motor siempre incluye los campos de estilo del build actual")
}

/// Animación persistida de la entrada (`"animation"`, `"none"` si
/// ausente/desconocida; legacy compatible: el campo único pasa a ser la de
/// entrada).
fn animation_of(entry: &Value) -> HudElementAnimation {
    entry
        .get("animation")
        .and_then(Value::as_str)
        .and_then(HudElementAnimation::parse)
        .unwrap_or_default()
}

/// Animación persistida de salida (`"exit_animation"`, `"none"` si ausente).
fn exit_animation_of(entry: &Value) -> HudElementAnimation {
    entry
        .get("exit_animation")
        .and_then(Value::as_str)
        .and_then(HudElementAnimation::parse)
        .unwrap_or_default()
}

/// Campo numérico opcional con fallback (animación en listas de tipos sin
/// animación o eventos de tests sin el campo).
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

/// Entra en modo edición de la pantalla (avisa al motor).
pub fn begin_edit(app: &mut EditorApp, scope: &str, screen_id: &str) {
    let scope = if scope == "menu" { "menu" } else { "player" };
    app.hud_editor.engine_edit_active = true;
    app.hud_editor.open = true;
    app.hud_editor.scope = scope.to_string();
    app.hud_editor.screen_id = screen_id.to_string();
    let screens = if scope == "menu" {
        &app.ui_screens.menu
    } else {
        &app.ui_screens.player
    };
    app.hud_editor.name_draft = screens
        .iter()
        .find(|screen| screen.id == screen_id)
        .map(|screen| screen.name.clone())
        .unwrap_or_default();
    app.hud_editor.editing_name = false;
    app.hud_editor.nested = None;
    app.hud_editor.open_cards.clear();
    app.hud_editor.text_drafts.clear();
    app.hud_editor.text_focused.clear();
    app.hud_editor.options_drafts.clear();
    app.hud_editor.option_edit_index = None;
    app.hud_editor.range_drafts.clear();
    app.hud_editor.metric_drafts.clear();
    app.hud_editor.pending_creation = None;
    app.hud_editor.mini_element = None;
    app.hud_editor.content_height = 0.0;
    app.hud_editor.z_drafts.clear();
    app.send_engine(json!({
        "cmd": "set_player_ui_edit_mode",
        "active": true,
        "scope": scope,
        "screen_id": screen_id,
    }));
}

/// Pantalla usada por el selector existente de «Añadir texto».
///
/// Mantiene el HUD que ya está en edición; si no hay ninguno, prefiere la
/// pantalla de jugador activa y después la primera disponible.
pub fn new_text_screen(app: &EditorApp) -> Option<&str> {
    if app.hud_editor.open && !app.hud_editor.screen_id.is_empty() {
        return Some(&app.hud_editor.screen_id);
    }
    app.ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .or_else(|| app.ui_screens.player.first())
        .map(|screen| screen.id.as_str())
}

/// Abre el selector nativo existente con la fuente del proyecto preseleccionada.
///
/// No crea el texto ni importa la fuente: el botón «Añadir» del selector sigue
/// siendo el encargado de enviar el comando al motor.
pub fn open_add_text_with_font(app: &mut EditorApp, font_path: &str) -> bool {
    if font_path.is_empty() {
        return false;
    }
    let Some(screen_id) = new_text_screen(app).map(str::to_owned) else {
        return false;
    };
    if !app.hud_editor.open || app.hud_editor.screen_id != screen_id {
        begin_edit(app, "player", &screen_id);
    }
    app.hud_editor.font_draft = font_path.to_owned();
    app.hud_editor.nested = Some(HudNested::SelectFont);
    true
}

/// Sale del modo edición (única salida por UI: ESC; la X solo oculta).
pub fn end_edit(app: &mut EditorApp) {
    app.hud_editor.engine_edit_active = false;
    app.hud_editor.open = false;
    app.hud_editor.nested = None;
    app.hud_editor.object_draw_active = false;
    app.hud_editor.content_height = 0.0;
    app.hud_editor.z_drafts.clear();
    app.hud_editor.open_cards.clear();
    app.hud_editor.text_drafts.clear();
    app.hud_editor.text_focused.clear();
    app.hud_editor.options_drafts.clear();
    app.hud_editor.option_edit_index = None;
    app.hud_editor.range_drafts.clear();
    app.hud_editor.metric_drafts.clear();
    app.hud_editor.pending_creation = None;
    app.hud_editor.mini_element = None;
    app.placement_hint = None;
    app.send_engine(json!({
        "cmd": "set_player_ui_edit_mode",
        "active": false,
    }));
    app.send_engine(json!({ "cmd": "set_player_ui_object_draw", "active": false }));
    // La caché puede guardar la pantalla recién editada (un menú o una
    // pantalla de jugador no activa): se repide la lista de la activa
    // para que los subs «Life»/«Belt» vuelvan a listar sin recargar.
    app.request_active_hud_elements_list();
}

/// `true` cuando el motor está en edición HUD: ESPEJO del flag del motor
/// que gobierna la grilla (`player_ui_edit_active`), compartido por el pill
/// de controles y la salida por ESC. No sigue a la apertura de ventanas:
/// cerrar la grande o la mini (`close_window`) no lo apaga; solo lo apagan
/// `end_edit` (ESC) y los resets globales sincronizados en `events.rs`.
pub fn hud_edit_active(app: &EditorApp) -> bool {
    app.hud_editor.engine_edit_active
}

/// Qué debe hacer el editor ante un ESC en el viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudEscapeAction {
    /// Sale del modo edición por completo (`end_edit`).
    ExitHudEdit,
    /// No sale: dibujo, texto en edición o diálogo anidado consumen el ESC.
    Defer,
    /// No hay edición HUD activa: ESC sigue su curso normal.
    Ignore,
}

/// Contexto de precedencia de la salida por ESC (puro, testeable).
#[derive(Clone, Copy, Debug)]
pub struct HudEscapeContext {
    pub hud_edit_active: bool,
    pub object_draw_active: bool,
    pub nested_open: bool,
    pub text_editing: bool,
}

/// ESC es la única salida de la edición HUD, con precedencias: dibujo de
/// objeto en curso (el motor lo cancela al recibir el ESC), texto en edición
/// en el viewport y diálogos anidados (fuente/textura/borrar) consumen el
/// ESC primero; solo sin nada de eso se sale por completo.
pub fn hud_escape_action(context: HudEscapeContext) -> HudEscapeAction {
    if !context.hud_edit_active {
        return HudEscapeAction::Ignore;
    }
    if context.object_draw_active || context.nested_open || context.text_editing {
        return HudEscapeAction::Defer;
    }
    HudEscapeAction::ExitHudEdit
}

/// Oculta las ventanas HUD (grande y mini) SIN salir del modo edición del
/// motor: la X de cualquier ventana solo cierra esa ventana. La edición
/// continúa (grilla y pill visibles) y se reentra con ESC o reabriendo la
/// modal grande desde el sidebar (`begin_edit` sobre edición ya activa es
/// idempotente en el motor). No envía comandos.
pub fn close_window(app: &mut EditorApp) {
    app.hud_editor.open = false;
    app.hud_editor.mini_element = None;
    app.hud_editor.nested = None;
    app.hud_editor.content_height = 0.0;
}

/// Resuelve el alta pendiente contra la lista del motor (por frame, FUERA de
/// la ventana nativa: es lo que permite que el slot la cree en absoluto).
///
/// - Con mini fijada: solo poda si su elemento ya no está en la lista
///   del motor para esta pantalla (borrado por otra vía que su propia
///   mini): limpia `mini_element`/`open_cards` y el slot nativo destruye
///   la ventana en el mismo frame. Lista de otra pantalla: no poda.
/// - Con id nuevo en lista (> techo al crear): fija `mini_element` e inserta
///   su tarjeta en `open_cards` (mismo comportamiento que tenía la ventana).
/// - Objeto cuyo dibujo terminó sin alta en lista (cancelado): limpia el
///   pendiente sin mini y SIN salir de edición (salir es solo ESC).
///
/// Se llama una sola vez por frame desde el host
/// (`EditorWindow::sync_element_config_window`, que corre en el redraw y en
/// `request_editor_redraw` antes de calcular `wants`).
pub fn resolve_creation(app: &mut EditorApp) {
    if let Some((kind, id)) = app.hud_editor.mini_element {
        if let Some(elements) = screen_elements_for_resolve(app)
            && !elements.iter().any(|e| e.kind == kind && e.id == id)
        {
            app.hud_editor.mini_element = None;
            app.hud_editor.open_cards.remove(&(kind, id));
        }
        return;
    }
    let Some((kind, ceiling)) = app.hud_editor.pending_creation else {
        return;
    };
    let elements = screen_elements_for_resolve(app).unwrap_or_default();
    let new_id = elements
        .iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.id)
        .filter(|id| ceiling.is_none_or(|max| *id > max))
        .min();
    if let Some(new_id) = new_id {
        app.hud_editor.pending_creation = None;
        app.hud_editor.mini_element = Some((kind, new_id));
        app.hud_editor.open_cards.clear();
        app.hud_editor.open_cards.insert((kind, new_id));
        return;
    }
    if kind == HudElementKind::Object && !app.hud_editor.object_draw_active {
        // Dibujo cancelado sin completar el polígono: no queda ningún
        // elemento a medias; la edición continúa (salida solo por ESC).
        app.hud_editor.pending_creation = None;
    }
}

/// Lista del motor para la pantalla en edición, o `None` si la caché es de
/// otra pantalla: la poda de la mini solo actúa con lista autoritativa (una
/// lista vacía de ESTA pantalla sí poda; una de otra, nunca).
fn screen_elements_for_resolve(app: &EditorApp) -> Option<Vec<HudElement>> {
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
        Some(app.hud_elements.items.clone())
    } else {
        None
    }
}

pub fn rename(app: &mut EditorApp, name: &str) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    let screens = if app.hud_editor.scope == "menu" {
        &mut app.ui_screens.menu
    } else {
        &mut app.ui_screens.player
    };
    if let Some(screen) = screens
        .iter_mut()
        .find(|screen| screen.id == app.hud_editor.screen_id)
    {
        screen.name = trimmed.to_string();
    }
    app.hud_editor.name_draft = trimmed.to_string();
    if app.hud_editor.scope == "menu" {
        app.sync_ui_menus();
    } else {
        app.sync_player_ui_screens();
    }
}

/// Texto del hint inferior del viewport mientras se dibuja un objeto HUD.
///
/// Controles reales del motor (`object.rs` + `edit.rs` en ambos motores):
/// clic izquierdo por punta, clic sobre la primera punta (≥3) para cerrar,
/// [Ctrl] alinea al cruce de cuadrícula más cercano y [Esc] cancela.
pub fn object_draw_hint_text(locale: crate::editor::cli::Locale) -> &'static str {
    crate::editor::i18n::tr(
        locale,
        "Click to add points; click the first point again to finish (min. 3). Hold [Ctrl] to snap to the nearest grid intersection. [Esc] cancels.",
    )
}

pub fn toggle_draw(app: &mut EditorApp, active: bool) {
    app.hud_editor.object_draw_active = active;
    if active {
        app.placement_hint = Some(object_draw_hint_text(app.cli.locale).to_string());
    } else {
        app.placement_hint = None;
    }
    app.send_engine(json!({ "cmd": "set_player_ui_object_draw", "active": active }));
}

fn hud_element_props_command(element: &HudElement, props: Value) -> Value {
    let mut command = json!({
        "cmd": "set_player_ui_hud_element_props",
        "element_kind": element.kind.as_str(),
        "id": element.id,
    });
    if let Some(object) = command.as_object_mut() {
        for (key, value) in props.as_object().expect("props es objeto") {
            let mut value = value.clone();
            if key == "text"
                && let Some(source) = value.as_str()
            {
                value = match element
                    .text_value
                    .as_ref()
                    .filter(|text| text.is_localized())
                {
                    Some(localized) => json!(localized),
                    None => json!(TextValue::literal(source)),
                };
            }
            object.insert(key.clone(), value);
        }
    }
    command
}

pub fn set_props(app: &mut EditorApp, element: &super::hud_editor::HudElement, props: Value) {
    app.send_engine(hud_element_props_command(element, props));
}

pub fn set_style(app: &mut EditorApp, id: u32, style: Value) {
    let mut command = json!({
        "cmd": "set_player_ui_object_style",
        "id": id,
        "fill_color": style.get("fill_color").cloned().unwrap_or(Value::Null),
        "clear_texture": style.get("clear_texture").and_then(Value::as_bool).unwrap_or(false),
        "live": style.get("live").and_then(Value::as_bool).unwrap_or(false),
        "skip_undo": style.get("skip_undo").and_then(Value::as_bool).unwrap_or(false),
    });
    if let Some(texture) = style.get("texture_path").and_then(Value::as_str) {
        command["texture_path"] = json!(texture);
    }
    app.send_engine(command);
}

pub fn add_from_asset(app: &mut EditorApp, is_font: bool, path: &str) {
    // Para fuentes, `path` vacío = fuente por defecto del motor (alta válida
    // sin elegir fuente en el selector). Para imágenes sigue siendo obligatorio.
    if path.is_empty() && !is_font {
        return;
    }
    let command = if is_font {
        json!({ "cmd": "add_player_ui_text_box", "font_path": path })
    } else {
        json!({ "cmd": "add_player_ui_image", "image_path": path })
    };
    app.send_engine(command);
    app.hud_editor.nested = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::ui_screens::UiScreenEntry;

    #[test]
    fn font_selector_preselects_asset_in_current_hud() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.hud_editor.open = true;
        app.hud_editor.screen_id = "hud-current".to_owned();
        app.hud_editor.font_draft = "old.ttf".to_owned();

        assert!(open_add_text_with_font(&mut app, "fonts/project.ttf"));

        assert_eq!(app.hud_editor.screen_id, "hud-current");
        assert_eq!(app.hud_editor.font_draft, "fonts/project.ttf");
        assert!(
            app.hud_editor
                .nested
                .as_ref()
                .is_some_and(|nested| matches!(nested, HudNested::SelectFont))
        );
        assert!(app.pending_engine.borrow().is_empty());
    }

    #[test]
    fn font_selector_opens_active_hud_when_editor_is_closed() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.ui_screens.player = vec![
            UiScreenEntry {
                id: "hud-first".to_owned(),
                name: "First".to_owned(),
                active: false,
                enabled: true,
                script_rhai: String::new(),
                open_key: String::new(),
            },
            UiScreenEntry {
                id: "hud-active".to_owned(),
                name: "Active HUD".to_owned(),
                active: true,
                enabled: true,
                script_rhai: String::new(),
                open_key: String::new(),
            },
        ];

        assert!(open_add_text_with_font(&mut app, "fonts/project.ttf"));

        assert!(app.hud_editor.open);
        assert_eq!(app.hud_editor.screen_id, "hud-active");
        assert_eq!(app.hud_editor.name_draft, "Active HUD");
        assert_eq!(app.hud_editor.font_draft, "fonts/project.ttf");
        assert!(
            app.hud_editor
                .nested
                .as_ref()
                .is_some_and(|nested| matches!(nested, HudNested::SelectFont))
        );
        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["cmd"], "set_player_ui_edit_mode");
        assert_eq!(pending[0]["screen_id"], "hud-active");
    }

    #[test]
    fn font_selector_requires_a_hud_and_a_nonempty_path() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.ui_screens.player.clear();
        app.hud_editor.font_draft = "keep.ttf".to_owned();

        assert!(!open_add_text_with_font(&mut app, "fonts/project.ttf"));
        assert!(!open_add_text_with_font(&mut app, ""));
        assert!(!app.hud_editor.open);
        assert_eq!(app.hud_editor.font_draft, "keep.ttf");
        assert!(app.hud_editor.nested.is_none());
        assert!(app.pending_engine.borrow().is_empty());
    }

    #[test]
    fn opening_and_closing_hud_clears_transient_layout_drafts() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.hud_editor.content_height = 320.0;
        app.hud_editor.z_drafts.insert(7, NumberDraft::default());

        begin_edit(&mut app, "player", "hud-main");

        assert!(app.hud_editor.z_drafts.is_empty());
        assert_eq!(app.hud_editor.content_height, 0.0);

        app.hud_editor.content_height = 320.0;
        app.hud_editor.z_drafts.insert(7, NumberDraft::default());
        end_edit(&mut app);

        assert!(app.hud_editor.z_drafts.is_empty());
        assert_eq!(app.hud_editor.content_height, 0.0);
    }

    #[test]
    fn resolve_creation_opens_the_mini_only_with_a_new_id() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.hud_editor.scope = "player".to_string();
        app.hud_editor.screen_id = "hud-main".to_string();
        app.hud_editor.pending_creation = Some((HudElementKind::Button, Some(3)));
        app.hud_elements.items = vec![HudElement {
            kind: HudElementKind::Button,
            id: 3,
            key: String::new(),
            script_rhai: String::new(),
            label: "Button".to_string(),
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
            shape_type: "rect".to_string(),
            round: 4.0,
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
            font_size: 30.0,
            padding_x: 12.0,
            padding_y: 12.0,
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
        }];

        // Lista aún sin el alta: mini sigue None y el pendiente intacto.
        resolve_creation(&mut app);
        assert_eq!(app.hud_editor.mini_element, None);
        assert_eq!(
            app.hud_editor.pending_creation,
            Some((HudElementKind::Button, Some(3)))
        );

        // Llega el alta (id 9 > techo 3): se fija la mini y su tarjeta.
        app.hud_elements.items.push(HudElement {
            id: 9,
            ..app.hud_elements.items[0].clone()
        });
        resolve_creation(&mut app);
        assert_eq!(
            app.hud_editor.mini_element,
            Some((HudElementKind::Button, 9))
        );
        assert!(
            app.hud_editor
                .open_cards
                .contains(&(HudElementKind::Button, 9))
        );
        assert_eq!(app.hud_editor.pending_creation, None);

        // Con mini fijada, resolve_creation es no-op aunque haya pendiente.
        app.hud_editor.pending_creation = Some((HudElementKind::Range, None));
        resolve_creation(&mut app);
        assert_eq!(
            app.hud_editor.mini_element,
            Some((HudElementKind::Button, 9))
        );
    }

    #[test]
    fn escape_exits_hud_edit_only_without_draw_nested_or_text_edit() {
        use super::HudEscapeAction::*;
        let base = super::HudEscapeContext {
            hud_edit_active: true,
            object_draw_active: false,
            nested_open: false,
            text_editing: false,
        };
        assert_eq!(super::hud_escape_action(base), ExitHudEdit);
        assert_eq!(
            super::hud_escape_action(super::HudEscapeContext {
                object_draw_active: true,
                ..base
            }),
            Defer
        );
        assert_eq!(
            super::hud_escape_action(super::HudEscapeContext {
                nested_open: true,
                ..base
            }),
            Defer
        );
        assert_eq!(
            super::hud_escape_action(super::HudEscapeContext {
                text_editing: true,
                ..base
            }),
            Defer
        );
        assert_eq!(
            super::hud_escape_action(super::HudEscapeContext {
                hud_edit_active: false,
                ..base
            }),
            Ignore
        );
    }

    #[test]
    fn close_window_hides_without_exiting_hud_edit() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        begin_edit(&mut app, "player", "hud-main");
        app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
        let queued_at_begin = app.pending_engine.borrow().len();

        close_window(&mut app);

        // Ventanas ocultas, pero SIN comando de salida y con el espejo del
        // motor en true: el pill de controles HUD sigue visible hasta ESC.
        assert!(app.hud_editor.engine_edit_active);
        assert!(hud_edit_active(&app));
        assert!(!app.hud_editor.open);
        assert_eq!(app.hud_editor.mini_element, None);
        assert_eq!(app.pending_engine.borrow().len(), queued_at_begin);
        let pending = app.pending_engine.borrow();
        assert!(
            pending
                .iter()
                .all(|cmd| cmd["cmd"] != "set_player_ui_edit_mode" || cmd["active"] != false)
        );
    }

    #[test]
    fn resolve_creation_prunes_a_mini_whose_element_left_the_list() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        begin_edit(&mut app, "player", "hud-main");
        app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
        app.hud_editor
            .open_cards
            .insert((HudElementKind::Button, 4));

        // Lista autoritativa de ESTA pantalla sin el elemento (borrado por
        // otra vía): la mini se poda sin leer ids colgantes.
        app.hud_elements.scope = "player".to_owned();
        app.hud_elements.screen_id = "hud-main".to_owned();
        app.hud_elements.items.clear();
        resolve_creation(&mut app);
        assert_eq!(app.hud_editor.mini_element, None);
        assert!(app.hud_editor.open_cards.is_empty());

        // Lista de OTRA pantalla: no es autoritativa, la mini se conserva.
        app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
        app.hud_elements.screen_id = "hud-other".to_owned();
        resolve_creation(&mut app);
        assert_eq!(
            app.hud_editor.mini_element,
            Some((HudElementKind::Button, 4))
        );
    }

    #[test]
    fn engine_edit_mirror_survives_window_close_and_falls_on_end_edit_and_resets() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        assert!(!app.hud_editor.engine_edit_active);

        begin_edit(&mut app, "player", "hud-main");
        assert!(app.hud_editor.engine_edit_active);
        assert!(hud_edit_active(&app));

        // Cerrar ventanas (mini y grande) NO apaga el espejo.
        app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
        close_window(&mut app);
        assert!(app.hud_editor.engine_edit_active);

        // end_edit (la salida por ESC) sí lo apaga.
        end_edit(&mut app);
        assert!(!app.hud_editor.engine_edit_active);

        // Un reset global (parada del motor) también lo apaga.
        begin_edit(&mut app, "player", "hud-main");
        assert!(app.hud_editor.engine_edit_active);
        app.handle_engine_event(&json!({ "event": "stopped" }));
        assert!(!app.hud_editor.engine_edit_active);
    }

    #[test]
    fn end_edit_reprobes_the_active_hud_list() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let active_id = app
            .ui_screens
            .player
            .iter()
            .find(|screen| screen.active)
            .expect("la app siembra una pantalla HUD activa")
            .id
            .clone();

        // Edición de un menú: la caché de elementos queda con esa
        // pantalla, que no es la activa de jugador de los subs.
        begin_edit(
            &mut app,
            "menu",
            rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID,
        );
        app.pending_engine.borrow_mut().clear();

        end_edit(&mut app);

        // Al salir se repide la lista de la pantalla activa (probe).
        assert!(!app.hud_editor.engine_edit_active);
        let pending = app.pending_engine.borrow();
        assert!(
            pending.iter().any(|cmd| {
                cmd["cmd"] == "set_player_ui_edit_mode"
                    && cmd["active"] == true
                    && cmd["scope"] == "player"
                    && cmd["screen_id"] == active_id
            }),
            "pending: {pending:?}"
        );
    }

    #[test]
    fn begin_edit_uses_the_menu_scope_and_name() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let id = rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID;

        begin_edit(&mut app, "menu", id);

        assert_eq!(app.hud_editor.scope, "menu");
        assert_eq!(
            app.hud_editor.name_draft,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_NAME
        );
        let pending = app.pending_engine.borrow();
        assert_eq!(pending[0]["scope"], "menu");
        assert_eq!(pending[0]["screen_id"], id);
    }

    #[test]
    fn hud_elements_preserve_serialized_text_values() {
        let localized = json!({
            "kind": "localized",
            "id": {"namespace": "player_ui", "key": "title"},
            "source": "Título"
        });
        let literal = json!({"kind": "literal", "value": "Jugar"});
        let elements = HudElements::from_event(&json!({
            "scope": "player",
            "screen_id": "main",
            "boxes": [{
                "id": 1,
                "text": localized,
                "text_color": [0.2, 0.4, 0.6, 0.9],
                "font_size": 26.0,
                "z_index": 2,
                "locked": false
            }],
            "buttons": [{
                "id": 2,
                "key": "vsync",
                "script_rhai": "fn on_click() {}",
                "text": literal,
                "shape_type": "rect",
                "round": 4.0,
                "background_color": [0.09, 0.1, 0.14, 1.0],
                "transparency_background": 0.94,
                "text_color": [0.96, 0.97, 1.0, 1.0],
                "transparency_text": 1.0,
                "hover_background_color": null,
                "pressed_background_color": null,
                "hover_text_color": null,
                "pressed_text_color": null,
                "border_color": [0.25, 0.52, 0.92, 1.0],
                "border_weight": 1.4,
                "font_size": 30.0,
                "padding_x": 12.0,
                "padding_y": 12.0,
                "z_index": 3,
                "locked": true
            }]
        }));

        assert_eq!(elements.items.len(), 2);
        assert_eq!(elements.items[0].label, "Título");
        assert!(
            elements.items[0]
                .text_value
                .as_ref()
                .is_some_and(TextValue::is_localized)
        );
        // Color y tamaño de la caja desde el payload de la lista.
        assert_eq!(elements.items[0].text_color, Some([0.2, 0.4, 0.6, 0.9]));
        assert_eq!(elements.items[0].font_size, 26.0);
        assert_eq!(elements.items[1].label, "Jugar");
        assert_eq!(
            elements.items[1]
                .text_value
                .as_ref()
                .and_then(TextValue::as_literal),
            Some("Jugar")
        );
        assert_eq!(elements.items[1].key, "vsync");
        assert_eq!(elements.items[1].script_rhai, "fn on_click() {}");
        // Estados en `null` en el payload: los cuatro a None.
        assert_eq!(elements.items[1].hover_background_color, None);
        assert_eq!(elements.items[1].pressed_background_color, None);
        assert_eq!(elements.items[1].hover_text_color, None);
        assert_eq!(elements.items[1].pressed_text_color, None);
    }

    #[test]
    fn hud_props_preserve_localized_text_and_wrap_plain_text_for_literals() {
        let element = HudElement {
            kind: HudElementKind::Text,
            id: 7,
            key: String::new(),
            script_rhai: String::new(),
            label: "Título".into(),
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
        };
        let localized = json!({
            "kind": "localized",
            "id": {"namespace": "player_ui", "key": "title"},
            "source": "Título"
        });
        let command =
            hud_element_props_command(&element, json!({"text": localized, "locked": true}));
        assert_eq!(command["text"], localized);
        assert_eq!(command["locked"], true);

        let command = hud_element_props_command(&element, json!({"text": "Texto"}));
        assert_eq!(
            command["text"],
            json!({"kind": "literal", "value": "Texto"})
        );

        let localized_value: TextValue = serde_json::from_value(localized).unwrap();
        let mut localized_element = element.clone();
        localized_element.text_value = Some(localized_value.clone());
        let command = hud_element_props_command(
            &localized_element,
            json!({"text": "Texto plano", "locked": true}),
        );
        assert_eq!(command["text"], json!(localized_value));
        assert_eq!(command["locked"], true);

        let mut literal_element = element;
        literal_element.text_value = Some(TextValue::literal("Jugar"));
        let command = hud_element_props_command(
            &literal_element,
            json!({"animation": "fade_in", "preview_animation": "enter"}),
        );
        assert_eq!(command["animation"], "fade_in");
        assert_eq!(command["preview_animation"], "enter");
        let command = hud_element_props_command(
            &literal_element,
            json!({"exit_animation": "fade_out", "preview_animation": "exit"}),
        );
        assert_eq!(command["exit_animation"], "fade_out");
        assert_eq!(command["preview_animation"], "exit");
        let command = hud_element_props_command(&literal_element, json!({"text": "Texto"}));
        assert_eq!(
            command["text"],
            json!({"kind": "literal", "value": "Texto"})
        );
    }

    #[test]
    fn hud_elements_preserve_button_and_text_styles_from_list_payload() {
        let elements = HudElements::from_event(&json!({
            "scope": "player",
            "screen_id": "main",
            "boxes": [{
                "id": 1,
                "font_path": "fonts/default.ttf",
                "font_name": "Default",
                "text": {"kind": "literal", "value": "Hola"},
                "text_color": [0.85, 0.15, 0.3, 1.0],
                "font_size": 34.0,
                "z_index": 1,
                "locked": false
            }],
            "buttons": [{
                "id": 2,
                "key": "play",
                "text": {"kind": "literal", "value": "Jugar"},
                "shape_type": "diamond",
                "round": 6.0,
                "background_color": [0.1, 0.2, 0.3, 0.9],
                "texture_path": "textures/btn.png",
                "transparency_background": 0.8,
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "transparency_text": 0.5,
                "hover_background_color": [0.1, 0.2, 0.3, 0.4],
                "pressed_background_color": [0.5, 0.6, 0.7, 0.8],
                "hover_text_color": [0.9, 0.9, 0.9, 1.0],
                "pressed_text_color": null,
                "font_path": "fonts/default.ttf",
                "font_name": "Default",
                "font_size": 42.0,
                "padding_x": 20.0,
                "padding_y": 14.0,
                "border_color": [0.25, 0.52, 0.92, 1.0],
                "border_weight": 2.0,
                "z_index": 2,
                "locked": false
            }],
            "text_inputs": [{
                "id": 3,
                "key": "player_name",
                "visible": false,
                "text": {"kind": "literal", "value": "Ana"},
                "placeholder": "Name",
                "max_length": 12,
                "read_only": true,
                "font_size": 28.0,
                "padding_x": 8.0,
                "padding_y": 6.0,
                "z_index": 3,
                "locked": true
            }],
            "ranges": [{
                "id": 4,
                "key": "volume",
                "value": 40.0,
                "min": 0.0,
                "max": 100.0,
                "step": 5.0,
                "z_index": 4,
                "locked": false
            }],
            "selects": [{
                "id": 5,
                "key": "quality",
                "options": ["Low", "High"],
                "selected": 1,
                "font_path": "fonts/default.ttf",
                "font_name": "Default",
                "font_size": 24.0,
                "padding_x": 6.0,
                "padding_y": 5.0,
                "z_index": 5,
                "locked": false
            }],
            "radios": [{
                "id": 6,
                "key": "mode",
                "options": ["A", "B"],
                "selected": 0,
                "font_path": "fonts/default.ttf",
                "font_name": "Default",
                "font_size": 20.0,
                "padding_x": 4.0,
                "padding_y": 3.0,
                "z_index": 6,
                "locked": false
            }]
        }));

        let text = &elements.items[0];
        assert_eq!(text.font_path, "fonts/default.ttf");
        assert_eq!(text.font_name, "Default");
        assert_eq!(text.text_color, Some([0.85, 0.15, 0.3, 1.0]));
        assert_eq!(text.font_size, 34.0);

        let button = &elements.items[1];
        assert_eq!(button.shape_type, "diamond");
        assert_eq!(button.round, 6.0);
        assert_eq!(button.background_color, Some([0.1, 0.2, 0.3, 0.9]));
        assert_eq!(button.texture_path.as_deref(), Some("textures/btn.png"));
        assert_eq!(button.transparency_background, 0.8);
        assert_eq!(button.text_color, Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(button.transparency_text, 0.5);
        // Estados desde el payload; `pressed_text_color` en null = None.
        assert_eq!(button.hover_background_color, Some([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(button.pressed_background_color, Some([0.5, 0.6, 0.7, 0.8]));
        assert_eq!(button.hover_text_color, Some([0.9, 0.9, 0.9, 1.0]));
        assert_eq!(button.pressed_text_color, None);
        assert_eq!(button.font_path, "fonts/default.ttf");
        assert_eq!(button.font_name, "Default");
        assert_eq!(button.font_size, 42.0);
        assert_eq!(button.padding_x, 20.0);
        assert_eq!(button.padding_y, 14.0);
        assert_eq!(button.border_color, Some([0.25, 0.52, 0.92, 1.0]));
        assert_eq!(button.border_weight, 2.0);

        let input = elements
            .items
            .iter()
            .find(|e| e.kind == HudElementKind::TextInput)
            .expect("text input desde el payload");
        assert_eq!(input.key, "player_name");
        assert_eq!(input.placeholder, "Name");
        assert_eq!(input.max_length, 12);
        assert!(input.read_only);
        assert_eq!(input.font_size, 28.0);
        assert_eq!(input.padding_x, 8.0);
        assert_eq!(input.padding_y, 6.0);

        let range = elements
            .items
            .iter()
            .find(|e| e.kind == HudElementKind::Range)
            .expect("range desde el payload");
        assert_eq!(range.key, "volume");
        assert_eq!(
            (
                range.range_value,
                range.range_min,
                range.range_max,
                range.range_step
            ),
            (40.0, 0.0, 100.0, 5.0)
        );

        let select = elements
            .items
            .iter()
            .find(|e| e.kind == HudElementKind::Select)
            .expect("select desde el payload");
        assert_eq!(select.options, ["Low", "High"]);
        assert_eq!(select.selected_index, 1);
        assert_eq!(select.font_size, 24.0);
        assert_eq!(select.padding_x, 6.0);
        assert_eq!(select.padding_y, 5.0);

        let radio = elements
            .items
            .iter()
            .find(|e| e.kind == HudElementKind::Radio)
            .expect("radio desde el payload");
        assert_eq!(radio.options, ["A", "B"]);
        assert_eq!(radio.selected_index, 0);
        assert_eq!(radio.font_size, 20.0);
        assert_eq!(radio.padding_x, 4.0);
        assert_eq!(radio.padding_y, 3.0);
    }

    #[test]
    fn hud_elements_parse_enter_and_exit_animations_for_every_kind() {
        let anim = json!({
            "animation": "slide_in_from_bottom",
            "animation_duration": 0.7,
            "animation_delay": 0.1,
            "animation_loop": true,
            "exit_animation": "fade_out",
            "exit_animation_duration": 0.4,
            "exit_animation_delay": 0.05,
            "exit_animation_loop": true
        });
        let with_anim = |mut item: Value| {
            let obj = item.as_object_mut().expect("objeto");
            for (key, value) in anim.as_object().expect("anim objeto") {
                obj.insert(key.clone(), value.clone());
            }
            item
        };
        let elements = HudElements::from_event(&json!({
            "scope": "player",
            "screen_id": "main",
            "boxes": [with_anim(json!({
                "id": 1,
                "text": {"kind": "literal", "value": "Hola"},
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "font_size": 24.0,
                "z_index": 1,
                "locked": false
            }))],
            "buttons": [with_anim(json!({
                "id": 2,
                "key": "play",
                "text": {"kind": "literal", "value": "Jugar"},
                "shape_type": "rect",
                "round": 4.0,
                "background_color": [0.1, 0.2, 0.3, 0.9],
                "transparency_background": 0.9,
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "transparency_text": 1.0,
                "font_path": "",
                "font_name": "",
                "border_color": [0.25, 0.52, 0.92, 1.0],
                "border_weight": 1.4,
                "font_size": 30.0,
                "padding_x": 12.0,
                "padding_y": 12.0,
                "z_index": 2,
                "locked": false
            }))],
            "images": [with_anim(json!({
                "id": 3,
                "image_name": "Icon",
                "z_index": 3,
                "locked": false
            }))],
            "objects": [with_anim(json!({
                "id": 4,
                "fill_color": [0.2, 0.3, 0.4, 1.0],
                "z_index": 4,
                "locked": false
            }))],
            "text_inputs": [with_anim(json!({
                "id": 5,
                "key": "name",
                "visible": true,
                "text": {"kind": "literal", "value": "Ana"},
                "placeholder": "Name",
                "max_length": 12,
                "read_only": false,
                "font_path": "",
                "font_name": "",
                "font_size": 28.0,
                "padding_x": 8.0,
                "padding_y": 6.0,
                "z_index": 5,
                "locked": false
            }))],
            "ranges": [with_anim(json!({
                "id": 6,
                "key": "volume",
                "visible": true,
                "value": 40.0,
                "min": 0.0,
                "max": 100.0,
                "step": 5.0,
                "z_index": 6,
                "locked": false
            }))],
            "selects": [with_anim(json!({
                "id": 7,
                "key": "quality",
                "visible": true,
                "options": ["Low", "High"],
                "selected": 0,
                "font_path": "",
                "font_name": "",
                "font_size": 24.0,
                "padding_x": 6.0,
                "padding_y": 5.0,
                "z_index": 7,
                "locked": false
            }))],
            "radios": [with_anim(json!({
                "id": 8,
                "key": "mode",
                "visible": true,
                "options": ["A", "B"],
                "selected": 0,
                "font_path": "",
                "font_name": "",
                "font_size": 20.0,
                "padding_x": 4.0,
                "padding_y": 3.0,
                "z_index": 8,
                "locked": false
            }))],
            "life_bars": [with_anim(json!({
                "id": 9,
                "key": "life",
                "visible": true,
                "script_rhai": "",
                "active": true,
                "max_health": 100.0,
                "current_health": 100.0,
                "show_text": true,
                "background_color": [0.09, 0.1, 0.14, 1.0],
                "transparency_background": 1.0,
                "fill_color": [0.16, 0.75, 0.35, 1.0],
                "transparency_fill": 1.0,
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "transparency_text": 1.0,
                "border_color": [0.25, 0.52, 0.92, 1.0],
                "border_weight": 1.4,
                "round": 4.0,
                "font_path": "",
                "font_name": "",
                "font_size": 30.0,
                "z_index": 9,
                "locked": false
            }))]
        }));

        assert_eq!(elements.items.len(), 9);
        for element in &elements.items {
            assert_eq!(
                element.animation,
                HudElementAnimation::SlideInFromBottom,
                "{:?}",
                element.kind
            );
            assert_eq!(element.animation_duration, 0.7);
            assert_eq!(element.animation_delay, 0.1);
            assert!(element.animation_loop);
            assert_eq!(
                element.exit_animation,
                HudElementAnimation::FadeOut,
                "{:?}",
                element.kind
            );
            assert_eq!(element.exit_animation_duration, 0.4);
            assert_eq!(element.exit_animation_delay, 0.05);
            assert!(element.exit_animation_loop);
        }
    }
}
