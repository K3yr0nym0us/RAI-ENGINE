use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::game_menu::NAMESPACE;
use serde_json::{Value, json};

use rai_engine_core::player_ui::scope::{self, UI_KINDS, UiSlot};

use crate::editor::app::EditorApp;

use super::types::{HudElement, HudElementKind, HudNested};

/// Entra en modo edici�n de la pantalla (avisa al motor).
pub fn begin_edit(app: &mut EditorApp, scope: &str, screen_id: &str) {
    let scope = if UI_KINDS.contains(&scope) {
        scope
    } else {
        "player"
    };
    app.hud_editor.engine_edit_active = true;
    app.hud_editor.open = true;
    app.hud_editor.scope = scope.to_string();
    app.hud_editor.screen_id = screen_id.to_string();
    app.hud_editor.name_draft = app
        .ui_screens
        .list(scope)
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

/// Pantalla usada por el selector existente de �A�adir texto�.
///
/// Mantiene el HUD que ya est� en edici�n; si no hay ninguno, prefiere la
/// pantalla de jugador activa y despu�s la primera disponible.
pub fn new_text_screen(app: &EditorApp) -> Option<&str> {
    if app.hud_editor.open && !app.hud_editor.screen_id.is_empty() {
        return Some(&app.hud_editor.screen_id);
    }
    let shown = app.shown_ui_screens().player;
    let id = app
        .ui_active(UiSlot::Hud)
        .or_else(|| shown.first().map(|screen| screen.id.clone()))?;
    app.ui_screens
        .player
        .iter()
        .find(|screen| screen.id == id)
        .map(|screen| screen.id.as_str())
}

/// Abre el selector nativo existente con la fuente del proyecto preseleccionada.
///
/// No crea el texto ni importa la fuente: el bot�n �A�adir� del selector sigue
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

/// Sale del modo edici�n (�nica salida por UI: ESC; la X solo oculta).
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

/// `true` cuando el motor est� en edici�n HUD: ESPEJO del flag del motor
/// que gobierna la grilla (`player_ui_edit_active`), compartido por el pill
/// de controles y la salida por ESC. No sigue a la apertura de ventanas:
/// cerrar la grande o la mini (`close_window`) no lo apaga; solo lo apagan
/// `end_edit` (ESC) y los resets globales sincronizados en `events.rs`.
pub fn hud_edit_active(app: &EditorApp) -> bool {
    app.hud_editor.engine_edit_active
}

/// Qu� debe hacer el editor ante un ESC en el viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudEscapeAction {
    /// Sale del modo edici�n por completo (`end_edit`).
    ExitHudEdit,
    /// No sale: dibujo, texto en edici�n o di�logo anidado consumen el ESC.
    Defer,
    /// No hay edici�n HUD activa: ESC sigue su curso normal.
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

/// ESC es la �nica salida de la edici�n HUD, con precedencias: dibujo de
/// objeto en curso (el motor lo cancela al recibir el ESC), texto en edici�n
/// en el viewport y di�logos anidados (fuente/textura/borrar) consumen el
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

/// Oculta las ventanas HUD (grande y mini) SIN salir del modo edici�n del
/// motor: la X de cualquier ventana solo cierra esa ventana. La edici�n
/// contin�a (grilla y pill visibles) y se reentra con ESC o reabriendo la
/// modal grande desde el sidebar (`begin_edit` sobre edici�n ya activa es
/// idempotente en el motor). No env�a comandos.
pub fn close_window(app: &mut EditorApp) {
    app.hud_editor.open = false;
    app.hud_editor.mini_element = None;
    app.hud_editor.nested = None;
    app.hud_editor.content_height = 0.0;
}

/// Resuelve el alta pendiente contra la lista del motor (por frame, FUERA de
/// la ventana nativa: es lo que permite que el slot la cree en absoluto).
///
/// - Con mini fijada: solo poda si su elemento ya no est� en la lista
///   del motor para esta pantalla (borrado por otra v�a que su propia
///   mini): limpia `mini_element`/`open_cards` y el slot nativo destruye
///   la ventana en el mismo frame. Lista de otra pantalla: no poda.
/// - Con id nuevo en lista (> techo al crear): fija `mini_element` e inserta
///   su tarjeta en `open_cards`.
/// - Objeto cuyo dibujo termin� sin alta en lista (cancelado): limpia el
///   pendiente sin mini y SIN salir de edici�n (salir es solo ESC).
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
        // Dibujo cancelado sin completar el pol�gono: no queda ning�n
        // elemento a medias; la edici�n contin�a (salida solo por ESC).
        app.hud_editor.pending_creation = None;
    }
}

/// Lista del motor para la pantalla en edici�n, o `None` si la cach� es de
/// otra pantalla: la poda de la mini solo act�a con lista autoritativa (una
/// lista vac�a de ESTA pantalla s� poda; una de otra, nunca).
fn screen_elements_for_resolve(app: &EditorApp) -> Option<Vec<HudElement>> {
    let editor_scope = app.hud_editor.scope.as_str();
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

/// Registers a new HUD, menu, belt or life bar in the current scene and syncs
/// the engine. It becomes the active one when its type has none.
pub fn create_screen(app: &mut EditorApp, scope: &str, name: &str) -> String {
    let id = app.ui_screens.next_id();
    register_screen(app, scope, name, id)
}

/// Registers a new inventory menu; its `inv_` id keeps it an inventory.
pub fn create_inventory_screen(app: &mut EditorApp, name: &str) -> String {
    let id = app.ui_screens.next_inventory_id();
    register_screen(app, "menu", name, id)
}

fn register_screen(app: &mut EditorApp, scope: &str, name: &str, id: String) -> String {
    let scene_id = app.ui_scene();
    app.ui_screens
        .list_mut(scope)
        .push(crate::editor::ui_screens::UiScreenEntry {
            id: id.clone(),
            name: name.to_string(),
            scene_id,
            ..Default::default()
        });
    app.sync_ui_kind(scope);
    app.activate_ui_if_free(&id);
    app.push_log(
        format!("[Interfaz de usuario] Pantalla «{name}» creada"),
        false,
    );
    id
}

/// Creates a belt or a life bar with its default content and opens its editor.
pub fn create_overlay(app: &mut EditorApp, kind: &str, name: &str) -> String {
    let id = create_screen(app, kind, name);
    begin_edit(app, kind, &id);
    if kind == "life" {
        app.hud_editor.pending_creation = Some((HudElementKind::LifeBar, None));
        app.send_engine(json!({ "cmd": "add_player_ui_life_bar" }));
    } else {
        app.send_engine(json!({ "cmd": "add_player_ui_template", "template": "belt" }));
    }
    id
}

/// Removes an entry from the catalog, its cached elements and the engine; its
/// type is left with none active where it was the active one.
pub fn delete_screen(app: &mut EditorApp, scope: &str, id: &str) {
    app.ui_screens
        .list_mut(scope)
        .retain(|screen| screen.id != id);
    app.sync_ui_kind(scope);
    scope::deactivate_elsewhere(&mut app.ui_screens.selections, id, None);
    app.sync_ui_selection();
}

pub fn rename(app: &mut EditorApp, name: &str) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    let kind = app.hud_editor.scope.clone();
    let screen_id = app.hud_editor.screen_id.clone();
    if let Some(screen) = app
        .ui_screens
        .list_mut(&kind)
        .iter_mut()
        .find(|screen| screen.id == screen_id)
    {
        screen.name = trimmed.to_string();
    }
    app.hud_editor.name_draft = trimmed.to_string();
    app.sync_ui_kind(&kind);
}

/// Texto del hint inferior del viewport mientras se dibuja un objeto HUD.
///
/// Controles reales del motor (`object.rs` + `edit.rs` en ambos motores):
/// clic izquierdo por punta, clic sobre la primera punta (=3) para cerrar,
/// [Shift] alinea al cruce de cuadr�cula m�s cercano y [Esc] cancela.
pub fn object_draw_hint_text(locale: crate::editor::cli::Locale) -> &'static str {
    crate::editor::i18n::tr(
        locale,
        "Click to add points; click the first point again to finish (min. 3). Hold [Shift] to snap to the nearest grid intersection. [Esc] cancels.",
    )
}

pub fn toggle_draw(app: &mut EditorApp, active: bool) {
    app.hud_editor.object_draw_active = active;
    if active {
        app.placement_hint = Some(super::object_draw_hint_text(app.cli.locale).to_string());
    } else {
        app.placement_hint = None;
    }
    app.send_engine(json!({ "cmd": "set_player_ui_object_draw", "active": active }));
}

/// The game menu's built-in texts follow the player's language until the
/// author writes their own.
fn replaces_menu_text(text: &TextValue, typed: &str) -> bool {
    matches!(
        text,
        TextValue::Localized(localized)
            if localized.id.namespace == NAMESPACE
                && localized.id.key.starts_with("menu.")
                && localized.source != typed
    )
}

pub(super) fn hud_element_props_command(element: &HudElement, props: Value) -> Value {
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
                    .filter(|text| text.is_localized() && !replaces_menu_text(text, source))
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

pub fn set_props(app: &mut EditorApp, element: &HudElement, props: Value) {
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
    // Para fuentes, `path` vac�o = fuente por defecto del motor (alta v�lida
    // sin elegir fuente en el selector). Para im�genes sigue siendo obligatorio.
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
