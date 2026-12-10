//! Estado del editor de HUD (pantallas Player UI) en ventana nativa.
//!
//! Los elementos se leen del evento `player_ui_text_boxes_list` del motor y
//! todas las acciones se envían como comandos del motor desde Rust.

use std::collections::HashMap;

use rai_engine_core::i18n::TextValue;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::ui::components::NumberDraft;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HudElementKind {
    Text,
    Button,
    Image,
    Object,
}

impl HudElementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Button => "button",
            Self::Image => "image",
            Self::Object => "object",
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
    /// Visibilidad del botón en play.
    pub visible: bool,
    pub label: String,
    pub text_value: Option<TextValue>,
    pub z_index: i32,
    pub locked: bool,
    pub fill_color: Option<[f32; 4]>,
    pub texture_path: Option<String>,
}

/// Submodal abierto sobre el editor de HUD.
#[derive(Debug, Clone)]
pub enum HudNested {
    SelectFont,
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

/// Lista de elementos del motor para la pantalla que se está editando.
#[derive(Debug, Clone, Default)]
pub struct HudElements {
    pub scope: String,
    pub screen_id: String,
    pub items: Vec<HudElement>,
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

fn visible_value(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(true)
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
                visible: true,
                label: text_value
                    .as_ref()
                    .map(|text| text.source_text().to_string())
                    .unwrap_or_default(),
                text_value,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                fill_color: None,
                texture_path: None,
            });
        }
        for entry in list("buttons") {
            let text_value = text_value(entry.get("text"));
            items.push(HudElement {
                kind: HudElementKind::Button,
                id: number(entry.get("id")),
                key: text(entry.get("key")),
                script_rhai: text(entry.get("script_rhai")),
                visible: visible_value(entry.get("visible")),
                label: text_value
                    .as_ref()
                    .map(|text| text.source_text().to_string())
                    .unwrap_or_default(),
                text_value,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                fill_color: None,
                texture_path: None,
            });
        }
        for entry in list("images") {
            items.push(HudElement {
                kind: HudElementKind::Image,
                id: number(entry.get("id")),
                key: String::new(),
                script_rhai: String::new(),
                visible: true,
                label: text(entry.get("image_name")),
                text_value: None,
                z_index: integer(entry.get("z_index")),
                locked: bool_value(entry.get("locked")),
                fill_color: None,
                texture_path: None,
            });
        }
        for entry in list("objects") {
            let id = number(entry.get("id"));
            items.push(HudElement {
                kind: HudElementKind::Object,
                id,
                key: String::new(),
                script_rhai: String::new(),
                visible: true,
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
                fill_color: color(entry.get("fill_color")),
                texture_path: entry
                    .get("texture_path")
                    .and_then(Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(str::to_string),
            });
        }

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
    app.hud_editor.open_group = 0;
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
}

/// Cierra la ventana nativa del HUD para colocar el elemento recién creado
/// en el viewport, SIN salir del modo edición del motor (a diferencia de
/// [`end_edit`]): los altas exigen `player_ui_edit_active`, el elemento nace
/// seleccionado y arrastrable en ese modo, y el dibujo de objeto también
/// está gateado por él. La única salida del modo edición es ESC
/// ([`hud_escape_action`]); cerrar ventanas solo oculta ([`close_window`]).
/// No envía ningún comando: el alta ya encolada manda antes que el cierre.
pub fn close_for_placement(app: &mut EditorApp) {
    app.hud_editor.open = false;
    app.hud_editor.nested = None;
    app.hud_editor.content_height = 0.0;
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
/// - Con mini ya fijada o sin pendiente: nada.
/// - Con id nuevo en lista (> techo al crear): fija `mini_element` e inserta
///   su tarjeta en `open_cards` (mismo comportamiento que tenía la ventana).
/// - Objeto cuyo dibujo terminó sin alta en lista (cancelado): limpia el
///   pendiente sin mini y SIN salir de edición (salir es solo ESC).
///
/// Se llama una sola vez por frame desde el host
/// (`EditorWindow::sync_element_config_window`, que corre en el redraw y en
/// `request_editor_redraw` antes de calcular `wants`).
pub fn resolve_creation(app: &mut EditorApp) {
    if app.hud_editor.mini_element.is_some() {
        return;
    }
    let Some((kind, ceiling)) = app.hud_editor.pending_creation else {
        return;
    };
    let elements = screen_elements_for_resolve(app);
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

fn screen_elements_for_resolve(app: &EditorApp) -> Vec<HudElement> {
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
        app.push_log(
            format!("[UI Menu] Pantalla renombrada a «{trimmed}»"),
            false,
        );
    } else {
        app.sync_player_ui_screens();
        app.push_log(format!("[HUD] Pantalla renombrada a «{trimmed}»"), false);
    }
}

pub fn toggle_draw(app: &mut EditorApp, active: bool) {
    app.hud_editor.object_draw_active = active;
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
    if path.is_empty() {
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
                script_rhai: String::new(),
                open_key: String::new(),
            },
            UiScreenEntry {
                id: "hud-active".to_owned(),
                name: "Active HUD".to_owned(),
                active: true,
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
            visible: true,
            label: "Button".to_string(),
            text_value: None,
            z_index: 0,
            locked: false,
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
    fn close_for_placement_keeps_engine_edit_mode_and_the_pending_creation() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        begin_edit(&mut app, "player", "hud-main");
        app.hud_editor.pending_creation = Some((HudElementKind::Button, Some(3)));
        app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
        let queued_at_begin = app.pending_engine.borrow().len();

        close_for_placement(&mut app);

        // La ventana se cierra pero el motor sigue en edición (el elemento
        // nace seleccionado/arrastrable y el dibujo de objeto pasa su gate):
        // ningún comando nuevo, y el pendiente/mini sobreviven al cierre.
        assert!(!app.hud_editor.open);
        assert_eq!(
            app.hud_editor.pending_creation,
            Some((HudElementKind::Button, Some(3)))
        );
        assert_eq!(
            app.hud_editor.mini_element,
            Some((HudElementKind::Button, 4))
        );
        assert_eq!(app.pending_engine.borrow().len(), queued_at_begin);

        // end_edit sí sale del modo edición y limpia pendiente y mini.
        end_edit(&mut app);
        assert_eq!(app.hud_editor.pending_creation, None);
        assert_eq!(app.hud_editor.mini_element, None);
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
                "z_index": 2,
                "locked": false
            }],
            "buttons": [{
                "id": 2,
                "key": "vsync",
                "script_rhai": "fn on_click() {}",
                "text": literal,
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
    }

    #[test]
    fn hud_props_preserve_localized_text_and_wrap_plain_text_for_literals() {
        let element = HudElement {
            kind: HudElementKind::Text,
            id: 7,
            key: String::new(),
            script_rhai: String::new(),
            visible: true,
            label: "Título".into(),
            text_value: None,
            z_index: 0,
            locked: false,
            fill_color: None,
            texture_path: None,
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
        let command = hud_element_props_command(&literal_element, json!({"text": "Texto"}));
        assert_eq!(
            command["text"],
            json!({"kind": "literal", "value": "Texto"})
        );
    }
}
