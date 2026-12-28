use crate::editor::app::EditorApp;

use super::rhai_console_ready;

/// Máximo de entradas del historial ↑/↓ de la consola Rhai.
pub(super) const CONSOLE_HISTORY_MAX: usize = 100;

pub(super) type ConsoleCandidate = rai_engine_core::scripting::ConsoleCompletionCandidate;

/// Sugerencia calculada para el texto/cursor actuales (pura, sin estado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConsoleSuggestion {
    /// Byte donde empieza el token bajo el cursor.
    pub(super) token_start: usize,
    /// Token (identificador y puntos) desde su inicio hasta el cursor.
    pub(super) token: String,
    /// Sufijo fantasma tras el cursor (solo con cursor al final y un único
    /// candidato); incluye `(` si el candidato es función.
    pub(super) ghost: Option<String>,
    /// Índice en el catálogo del candidato del ghost.
    pub(super) ghost_candidate: Option<usize>,
    /// Índices del catálogo para la lista tras `engine.` (orden alfabético).
    pub(super) filtered: Vec<usize>,
    /// ¿Cuelga una lista del token actual? (sin filtrar: el filtro de
    /// supresión por Esc vive en el estado de la app).
    pub(super) popup_open: bool,
}

/// Extrae el token (run de `[A-Za-z0-9_.]`) que termina en `cursor`.
pub(super) fn console_token_at(text: &str, cursor: usize) -> (usize, String) {
    let cursor = cursor.min(text.len());
    let mut start = cursor;
    while start > 0 {
        let prev = text[..start].chars().last().unwrap_or('\0');
        if prev.is_ascii_alphanumeric() || prev == '_' || prev == '.' {
            start -= prev.len_utf8();
        } else {
            break;
        }
    }
    (start, text[start..cursor].to_string())
}

/// ¿Está el cursor dentro de una cadena `"…"` de la línea?
pub(super) fn console_cursor_in_string(text: &str, cursor: usize) -> bool {
    let mut in_string = false;
    let mut escaped = false;
    for c in text[..cursor.min(text.len())].chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            in_string = !in_string;
        }
    }
    in_string
}

/// Calcula ghost y lista para `text`/`cursor` contra el catálogo. Sin token
/// o dentro de una cadena no hay sugerencia. El pool sin punto son solo los
/// namespaces (para que `en` complete `engine` sin competir con `engine.*`).
pub(super) fn console_suggestion(
    text: &str,
    cursor: usize,
    candidates: &[ConsoleCandidate],
) -> ConsoleSuggestion {
    let mut cursor = cursor.min(text.len());
    while cursor > 0 && !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let (token_start, token) = console_token_at(text, cursor);
    let mut suggestion = ConsoleSuggestion {
        token_start,
        token: token.clone(),
        ghost: None,
        ghost_candidate: None,
        filtered: Vec::new(),
        popup_open: false,
    };
    if console_cursor_in_string(text, cursor) {
        let mut filtered: Vec<usize> = candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                !candidate.detail.is_empty() && candidate.label.starts_with(&token)
            })
            .map(|(index, _)| index)
            .collect();
        filtered.sort_by(|&a, &b| candidates[a].label.cmp(&candidates[b].label));
        suggestion.popup_open = !filtered.is_empty();
        suggestion.filtered = filtered;
        return suggestion;
    }
    if token.is_empty() {
        return suggestion;
    }

    let has_dot = token.contains('.');
    let matches: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            candidate.label.contains('.') == has_dot && candidate.label.starts_with(&token)
        })
        .map(|(index, _)| index)
        .collect();

    // Ghost: único candidato y cursor al final del texto (sin pisar nada).
    if cursor == text.len() && matches.len() == 1 {
        let candidate = &candidates[matches[0]];
        let mut ghost = candidate.label[token.len()..].to_string();
        if candidate.is_function {
            ghost.push('(');
        }
        if !ghost.is_empty() {
            suggestion.ghost = Some(ghost);
            suggestion.ghost_candidate = Some(matches[0]);
        }
    }

    // Lista: solo tras `<namespace>.`, con los miembros que casan el prefijo.
    if has_dot {
        let namespace = candidates
            .iter()
            .find(|candidate| !candidate.label.contains('.'))
            .map(|candidate| candidate.label.as_str());
        let member_prefix = namespace
            .map(|ns| token.starts_with(&format!("{ns}.")))
            .unwrap_or(false);
        if member_prefix {
            let mut filtered = matches;
            filtered.sort_by(|&a, &b| candidates[a].label.cmp(&candidates[b].label));
            suggestion.popup_open = !filtered.is_empty();
            suggestion.filtered = filtered;
        }
    }
    suggestion
}

/// Aplica un candidato: reemplaza el token hasta el cursor, deja el cursor
/// tras lo insertado y conserva intacto el resto de la línea.
pub(super) fn apply_console_completion(
    text: &str,
    token_start: usize,
    cursor: usize,
    candidate: &ConsoleCandidate,
) -> (String, usize) {
    let mut insert = candidate.label.clone();
    if candidate.is_function {
        insert.push('(');
    }
    let mut out = String::with_capacity(text.len() + insert.len());
    out.push_str(&text[..token_start]);
    out.push_str(&insert);
    out.push_str(&text[cursor..]);
    let new_cursor = token_start + insert.len();
    (out, new_cursor)
}

/// ¿Adónde va una flecha ↑/↓ en el campo? Lista si está abierta; historial
/// de la consola si no.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConsoleArrowAction {
    CompleteUp,
    CompleteDown,
    HistoryUp,
    HistoryDown,
}

pub(super) fn console_arrow_action(popup_open: bool, downwards: bool) -> ConsoleArrowAction {
    match (popup_open, downwards) {
        (true, true) => ConsoleArrowAction::CompleteDown,
        (true, false) => ConsoleArrowAction::CompleteUp,
        (false, true) => ConsoleArrowAction::HistoryDown,
        (false, false) => ConsoleArrowAction::HistoryUp,
    }
}

/// Regla de Enter: con la lista abierta y selección *activamente* navegada
/// (↑/↓ o hover) acepta; en cualquier otro caso envía el snippet.
pub(super) fn enter_accepts_completion(popup_open: bool, active_selection: bool) -> bool {
    popup_open && active_selection
}

/// Mueve el resaltado de la lista con wrap-around (↑/↓ del popup).
pub(super) fn completion_move(
    current: Option<usize>,
    len: usize,
    downwards: bool,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        Some(index) if downwards => (index + 1) % len,
        Some(index) => (index + len - 1) % len,
        None if downwards => 0,
        None => len - 1,
    })
}

/// Posición del cursor del campo en bytes (estado `TextEdit` persistido);
/// sin estado conocido, al final del texto.
pub(super) fn console_cursor_byte(ctx: &egui::Context, id: Option<egui::Id>, text: &str) -> usize {
    let Some(id) = id else {
        return text.len();
    };
    let Some(state) = egui::widgets::text_edit::TextEditState::load(ctx, id) else {
        return text.len();
    };
    let Some(range) = state.cursor.char_range() else {
        return text.len();
    };
    match text.char_indices().nth(range.primary.index.into()) {
        Some((byte, _)) => byte,
        None => text.len(),
    }
}

/// Fija el cursor del campo (índice en caracteres, como lo guarda egui).
pub(super) fn set_console_cursor(
    ctx: &egui::Context,
    id: Option<egui::Id>,
    text: &str,
    cursor_byte: usize,
) {
    let Some(id) = id else {
        return;
    };
    let mut state = egui::widgets::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let char_index = text[..cursor_byte.min(text.len())].chars().count();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(char_index),
        )));
    state.store(ctx, id);
}

/// Carga (una vez por sesión) el catálogo del perfil del proyecto.
pub(super) fn ensure_console_candidates(app: &mut EditorApp) {
    if app.rhai_console_candidates.is_empty() {
        let profile = if app.cli.context.is_3d() {
            rai_engine_core::scripting::ScriptEngineProfile::Engine3d
        } else {
            rai_engine_core::scripting::ScriptEngineProfile::Engine2d
        };
        app.rhai_console_candidates =
            rai_engine_core::scripting::console_completion_candidates(profile);
        for item in &app.project_state.items {
            let Some(id) = item.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(id);
            app.rhai_console_candidates.push(
                rai_engine_core::scripting::ConsoleCompletionCandidate {
                    label: id.to_string(),
                    name: id.to_string(),
                    is_function: false,
                    detail: name.to_string(),
                },
            );
        }
    }
}

/// Resetea la selección cuando cambia el token (al teclear/borrar/aceptar) y
/// la constriñe a la lista vigente; sin lista no hay selección activa.
pub(super) fn refresh_completion_state(app: &mut EditorApp, suggestion: &ConsoleSuggestion) {
    if suggestion.token != app.rhai_console_completion_token {
        app.rhai_console_completion_token = suggestion.token.clone();
        app.rhai_console_completion_suppressed = None;
        app.rhai_console_completion_active = false;
        app.rhai_console_completion_index = if suggestion.filtered.is_empty() {
            None
        } else {
            Some(0)
        };
    }
    if suggestion.filtered.is_empty() {
        app.rhai_console_completion_index = None;
        app.rhai_console_completion_active = false;
    } else if let Some(index) = app.rhai_console_completion_index
        && index >= suggestion.filtered.len()
    {
        app.rhai_console_completion_index = Some(suggestion.filtered.len() - 1);
    }
}

pub(super) fn completion_suppressed(app: &EditorApp, suggestion: &ConsoleSuggestion) -> bool {
    !suggestion.token.is_empty()
        && app.rhai_console_completion_suppressed.as_deref() == Some(suggestion.token.as_str())
}

/// Inserta un candidato en el borrador y deja el cursor tras lo insertado.
/// No envía nada: completar ≠ ejecutar.
pub(super) fn accept_console_candidate(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    candidate_index: usize,
) {
    let Some(candidate) = app.rhai_console_candidates.get(candidate_index).cloned() else {
        return;
    };
    let cursor = console_cursor_byte(ui.ctx(), app.rhai_console_field_id, &app.rhai_console_input);
    let (token_start, _) = console_token_at(&app.rhai_console_input, cursor);
    let (text, new_cursor) =
        apply_console_completion(&app.rhai_console_input, token_start, cursor, &candidate);
    app.rhai_console_input = text;
    set_console_cursor(
        ui.ctx(),
        app.rhai_console_field_id,
        &app.rhai_console_input,
        new_cursor,
    );
    // El click en la lista no debe dejar el campo desenfocado (el teclado
    // sigue gobernando Tab/Enter/flechas tras aceptar).
    if let Some(id) = app.rhai_console_field_id {
        ui.ctx().memory_mut(|memory| memory.request_focus(id));
        app.rhai_console_focused = true;
    }
    app.rhai_console_completion_index = None;
    app.rhai_console_completion_active = false;
    app.rhai_console_completion_suppressed = None;
    app.rhai_console_completion_token = String::new();
}

/// Envía el borrador al motor como `eval_rhai_snippet`, lo registra como
/// línea `>` en la propia consola y guarda la entrada en el historial. El
/// resultado (o el error) vuelve como evento del motor y se pinta como la
/// línea siguiente. Sin motor listo no se envía ni se registra nada.
pub(super) fn submit_rhai_console(app: &mut EditorApp) {
    let source = app.rhai_console_input.trim().to_string();
    if source.is_empty() || !rhai_console_ready(app.status) {
        return;
    }
    app.rhai_console_input.clear();
    app.rhai_console_draft = None;
    app.rhai_console_history_index = None;
    app.rhai_console_completion_index = None;
    app.rhai_console_completion_active = false;
    app.rhai_console_completion_suppressed = None;
    app.rhai_console_completion_token = String::new();
    if app.rhai_console_history.last() != Some(&source) {
        app.rhai_console_history.push(source.clone());
        if app.rhai_console_history.len() > CONSOLE_HISTORY_MAX {
            let excess = app.rhai_console_history.len() - CONSOLE_HISTORY_MAX;
            app.rhai_console_history.drain(0..excess);
        }
    }
    app.push_log(format!("[Consola] > {source}"), false);
    app.send_engine(serde_json::json!({
        "cmd": "eval_rhai_snippet",
        "source": source,
    }));
}

/// ↑: retrocede en el historial guardando el borrador en curso la primera vez.
pub(super) fn rhai_history_prev(app: &mut EditorApp) {
    if app.rhai_console_history.is_empty() {
        return;
    }
    match app.rhai_console_history_index {
        None => {
            app.rhai_console_draft = Some(std::mem::take(&mut app.rhai_console_input));
            let last = app.rhai_console_history.len() - 1;
            app.rhai_console_history_index = Some(last);
            app.rhai_console_input = app.rhai_console_history[last].clone();
        }
        Some(0) => {}
        Some(index) => {
            app.rhai_console_history_index = Some(index - 1);
            app.rhai_console_input = app.rhai_console_history[index - 1].clone();
        }
    }
}

/// ↓: avanza en el historial; al pasar la última entrada restaura el borrador.
pub(super) fn rhai_history_next(app: &mut EditorApp) {
    let Some(index) = app.rhai_console_history_index else {
        return;
    };
    if index + 1 < app.rhai_console_history.len() {
        app.rhai_console_history_index = Some(index + 1);
        app.rhai_console_input = app.rhai_console_history[index + 1].clone();
    } else {
        app.rhai_console_history_index = None;
        app.rhai_console_input = app.rhai_console_draft.take().unwrap_or_default();
    }
}
