//! Consola inferior del editor.
//!
//! Fondo `#03050d`, borde superior `#202545`, monospace pequeño, verde para
//! eventos y rojo para errores, con auto-scroll. Arriba lleva una franja de capas
//! para ajustar la verbosidad en caliente.

use egui::{Align, Layout, Rect, RichText, TextStyle, WidgetText};
use rai_engine_core::logging::{LogLayer, LogVerbosity};

use crate::editor::app::{EditorApp, EditorStatus};
use crate::editor::i18n::tr;
use crate::editor::ui::components as ui_kit;

/// Bootstrap `small` sobre base 14 px (0.875em).
const LOG_FONT_SIZE: f32 = 12.5;

/// Ancho del combo de nivel de la consola.
const LOG_LEVEL_WIDTH: f32 = 62.0;

/// Alto de la franja de filtros. Algo mayor que `interact_size.y` para que el
/// combo de nivel entre completo y el contenido quede centrado.
const LOG_STRIP_HEIGHT: f32 = 26.0;

/// Niveles del combo, de menor a mayor verbosidad.
const LOG_LEVELS: [(&str, &str); 3] = [("info", "Info"), ("debug", "Debug"), ("trace", "Trace")];

/// Alto del campo de la consola: el mismo que el botón Enviar del catálogo
/// (`modal_button` mide 30 en `widgets.rs`). El campo nunca supera este
/// alto: `text_field_margin_y` garantiza fila+márgenes ≤ pedido.
const CONSOLE_FIELD_HEIGHT: f32 = 30.0;

/// Márgenes verticales del `Frame` de la fila de la consola (arriba y abajo).
const CONSOLE_ROW_MARGIN_Y: i8 = 7;

/// Alto TOTAL de la fila de la consola Rhai inferior, descompuesto: márgenes
/// del `Frame` (7+7) + fila (el mayor entre campo y botón, ambos 30). La
/// vista de logs descuenta exactamente esto, para que el contenido llene
/// el panel sin exceso: un solo px de más se realimenta frame a frame
/// porque `Panel::bottom` persiste el rect del contenido como nuevo tamaño.
const CONSOLE_INPUT_ROW_HEIGHT: f32 = 2.0 * (CONSOLE_ROW_MARGIN_Y as f32) + CONSOLE_FIELD_HEIGHT;

/// Alto del scroll de logs para un alto disponible dado dentro del `Frame`
/// de logs: todo el disponible menos la fila de la consola, para que
/// franja + frame de logs (incl. su margen inferior) + fila == panel.
fn console_scroll_max_height(available_inside_logs_frame: f32) -> f32 {
    (available_inside_logs_frame - CONSOLE_INPUT_ROW_HEIGHT).max(24.0)
}

/// Ancho del botón Enviar de la consola Rhai.
const CONSOLE_SEND_WIDTH: f32 = 100.0;

/// Máximo de entradas del historial ↑/↓ de la consola Rhai.
const CONSOLE_HISTORY_MAX: usize = 100;

/// Alto máximo de la lista de autocompletado de la consola Rhai.
const CONSOLE_POPUP_MAX_HEIGHT: f32 = 176.0;

/// Ancho máximo de la lista de autocompletado de la consola Rhai.
const CONSOLE_POPUP_MAX_WIDTH: f32 = 460.0;

/// Alto estimado de cada fila de la lista de autocompletado.
const CONSOLE_POPUP_ITEM_HEIGHT: f32 = 22.0;

/// Opacidad del ghost text del autocompletado.
const CONSOLE_GHOST_ALPHA: f32 = 0.5;

/// ¿Está listo el motor para operar la fila de la consola? La misma
/// condición que la franja de filtros de logs: solo `Ready` habilita campo,
/// botón y autocompletado. Deshabilitar nunca limpia borrador ni historial.
fn rhai_console_ready(status: EditorStatus) -> bool {
    status == EditorStatus::Ready
}

/// La fila solo procesa teclado y sugerencias con motor listo y foco: sin
/// `Ready` no hay consumo de teclas del campo ni ghost/lista, aunque
/// quedara un foco anterior registrado.
fn console_row_active(ready: bool, focused: bool) -> bool {
    ready && focused
}

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    let text = app.text();
    let enabled = rhai_console_ready(app.status);

    // Sin separación entre la franja de filtros, la línea y la consola.
    ui.spacing_mut().item_spacing.y = 0.0;

    // El `Frame` del Panel pinta su fondo solo hasta donde llega el contenido
    // (`min_rect`). Forzamos esa altura al rect completo para que el LOG_BG
    // cubra todo el panel aunque haya pocas líneas de log.
    let panel_height = ui.max_rect().height();
    ui.set_min_height(panel_height);

    // Como en las barras laterales: sin motor listo, la franja queda inerte y
    // atenuada. La consola (texto y copia) no se gatea: es lectura local de
    // logs ya capturados, útil justo durante el arranque y el error.
    ui.add_enabled_ui(enabled, |ui| log_layer_strip(ui, app));

    // `border-top: 1px solid #202545` del `.console-panel`, por encima de la franja.
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        egui::Stroke::new(1.0, crate::editor::theme::METRICS_BORDER),
    );

    // Única fuente del texto de la consola: esta misma cadena se pinta en el
    // `TextEdit` y la copia el botón de abajo, byte a byte y con los filtros
    // de este frame (`app.log` ya es la vista filtrada por capas y nivel).
    let full = console_text(app);

    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            // Sin margen superior: los logs empiezan justo bajo la línea divisoria.
            top: 0,
            bottom: 7,
        })
        .show(ui, |ui| {
            // Sin separación extra: React apila los <div> con el line-height.
            ui.spacing_mut().item_spacing.y = 0.0;

            // La fila de la consola Rhai va fija bajo los logs: la vista se
            // queda con el alto restante del panel.
            let scroll_max_height = console_scroll_max_height(ui.available_height());
            egui::ScrollArea::vertical()
                .max_height(scroll_max_height)
                // Sin esto, el área impone un mínimo interno de 64px y por
                // debajo de ~147px de panel el contenido desborda: el panel
                // persistido adopta ese exceso y el divisor deja de mandar.
                .min_scrolled_height(0.0)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    // Altura visible del panel: el `TextEdit` la usa como mínimo para
                    // que la consola llene el alto al arrastrar el divisor.
                    let fill_height = ui.available_height();
                    if app.log.is_empty() {
                        ui.label(
                            RichText::new(text.empty_log)
                                .monospace()
                                .size(LOG_FONT_SIZE)
                                .color(crate::editor::theme::TEXT_MUTED),
                        );
                        return;
                    }

                    // Un único `TextEdit` de solo lectura: egui no copia bien
                    // selecciones que cruzan varios `Label` independientes.
                    // `desired_width` finito = wrap al ancho real de la consola
                    // (INFINITY desactiva el wrap y corta las líneas largas).
                    let mut view: &str = &full;
                    let mut layouter =
                        |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                            let font = egui::TextStyle::Monospace.resolve(ui.style());
                            let mut job = egui::text::LayoutJob::default();
                            job.wrap.max_width = wrap_width;
                            // Las líneas muy largas sin espacios también deben partirse.
                            job.wrap.break_anywhere = true;
                            for line in buf.as_str().split_inclusive('\n') {
                                let color = if line.starts_with("[ERROR] ") {
                                    crate::editor::theme::DANGER
                                } else if line.starts_with("[WARN] ") {
                                    crate::editor::theme::WARNING
                                } else {
                                    crate::editor::theme::SUCCESS
                                };
                                job.append(
                                    line,
                                    0.0,
                                    egui::TextFormat {
                                        font_id: font.clone(),
                                        color,
                                        ..Default::default()
                                    },
                                );
                            }
                            ui.fonts_mut(|fonts| fonts.layout_job(job))
                        };
                    ui.add(
                        egui::TextEdit::multiline(&mut view)
                            .id_salt("editor_log_text")
                            .font(egui::TextStyle::Monospace)
                            .text_color(crate::editor::theme::SUCCESS)
                            .frame(egui::Frame::NONE)
                            .background_color(egui::Color32::TRANSPARENT)
                            .desired_width(ui.available_width())
                            .desired_rows(app.log.len().min(200))
                            .min_size(egui::vec2(ui.available_width(), fill_height))
                            .layouter(&mut layouter),
                    );
                });
        });

    // Consola Rhai: input fijo en la parte inferior del cuadro de logs. El
    // mismo gating que la franja de filtros: hasta `Ready`, campo, ghost,
    // lista y botón quedan inertes (el borrador no se limpia).
    ui.add_enabled_ui(enabled, |ui| console_input_row(ui, app));

    // Botón flotante de copia: solo icono y borde, sobre los logs a la derecha.
    {
        let size = 26.0;
        let top = rect.top() + ui.spacing().interact_size.y + 14.0;
        let button_rect = Rect::from_min_size(
            egui::pos2(rect.right() - 16.0 - size, top),
            egui::vec2(size, size),
        );
        let response = ui.put(
            button_rect,
            egui::Button::new(RichText::new(egui_phosphor::regular::COPY).size(14.0)),
        );
        let clicked = response.clicked();
        // egui 0.36 trae `visuals.interact_cursor = None`: los botones no ponen
        // el cursor de mano por sí solos, hay que pedirlo explícitamente.
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr(app.cli.locale, "Copy logs"));
        if clicked {
            // Exactamente la cadena pintada arriba (`full`), no otra lectura.
            ui.ctx().copy_text(full);
        }
    }
}

/// Texto de la consola visible (una línea por entrada, errores prefijados).
/// Es la única fuente tanto del `TextEdit` como de la copia del botón:
/// `app.log` ya lleva los filtros de capas y nivel aplicados.
fn console_text(app: &EditorApp) -> String {
    app.log_as_text()
}

type ConsoleCandidate = rai_engine_core::scripting::ConsoleCompletionCandidate;

/// Sugerencia calculada para el texto/cursor actuales (pura, sin estado).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConsoleSuggestion {
    /// Byte donde empieza el token bajo el cursor.
    token_start: usize,
    /// Token (identificador y puntos) desde su inicio hasta el cursor.
    token: String,
    /// Sufijo fantasma tras el cursor (solo con cursor al final y un único
    /// candidato); incluye `(` si el candidato es función.
    ghost: Option<String>,
    /// Índice en el catálogo del candidato del ghost.
    ghost_candidate: Option<usize>,
    /// Índices del catálogo para la lista tras `engine.` (orden alfabético).
    filtered: Vec<usize>,
    /// ¿Cuelga una lista del token actual? (sin filtrar: el filtro de
    /// supresión por Esc vive en el estado de la app).
    popup_open: bool,
}

/// Extrae el token (run de `[A-Za-z0-9_.]`) que termina en `cursor`.
fn console_token_at(text: &str, cursor: usize) -> (usize, String) {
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
fn console_cursor_in_string(text: &str, cursor: usize) -> bool {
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
fn console_suggestion(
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
    if token.is_empty() || console_cursor_in_string(text, cursor) {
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
fn apply_console_completion(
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
enum ConsoleArrowAction {
    CompleteUp,
    CompleteDown,
    HistoryUp,
    HistoryDown,
}

fn console_arrow_action(popup_open: bool, downwards: bool) -> ConsoleArrowAction {
    match (popup_open, downwards) {
        (true, true) => ConsoleArrowAction::CompleteDown,
        (true, false) => ConsoleArrowAction::CompleteUp,
        (false, true) => ConsoleArrowAction::HistoryDown,
        (false, false) => ConsoleArrowAction::HistoryUp,
    }
}

/// Regla de Enter: con la lista abierta y selección *activamente* navegada
/// (↑/↓ o hover) acepta; en cualquier otro caso envía el snippet.
fn enter_accepts_completion(popup_open: bool, active_selection: bool) -> bool {
    popup_open && active_selection
}

/// Mueve el resaltado de la lista con wrap-around (↑/↓ del popup).
fn completion_move(current: Option<usize>, len: usize, downwards: bool) -> Option<usize> {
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
fn console_cursor_byte(ctx: &egui::Context, id: Option<egui::Id>, text: &str) -> usize {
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
fn set_console_cursor(ctx: &egui::Context, id: Option<egui::Id>, text: &str, cursor_byte: usize) {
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
fn ensure_console_candidates(app: &mut EditorApp) {
    if app.rhai_console_candidates.is_empty() {
        let profile = if app.cli.context.is_3d() {
            rai_engine_core::scripting::ScriptEngineProfile::Engine3d
        } else {
            rai_engine_core::scripting::ScriptEngineProfile::Engine2d
        };
        app.rhai_console_candidates =
            rai_engine_core::scripting::console_completion_candidates(profile);
    }
}

/// Resetea la selección cuando cambia el token (al teclear/borrar/aceptar) y
/// la constriñe a la lista vigente; sin lista no hay selección activa.
fn refresh_completion_state(app: &mut EditorApp, suggestion: &ConsoleSuggestion) {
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

fn completion_suppressed(app: &EditorApp, suggestion: &ConsoleSuggestion) -> bool {
    !suggestion.token.is_empty()
        && app.rhai_console_completion_suppressed.as_deref() == Some(suggestion.token.as_str())
}

/// Inserta un candidato en el borrador y deja el cursor tras lo insertado.
/// No envía nada: completar ≠ ejecutar.
fn accept_console_candidate(ui: &mut egui::Ui, app: &mut EditorApp, candidate_index: usize) {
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

/// Fila inferior de la consola Rhai: un campo de una línea a todo ancho más
/// el botón Enviar del catálogo, con autocompletado tipo VSCode.
///
/// Teclas (solo con el campo enfocado, interceptadas antes de pintar el
/// `TextEdit` para que este no las procese):
/// - **Tab**: acepta el ghost visible; si hay lista abierta, su elemento
///   resaltado (el primero por defecto). Sin nada que aceptar, Tab no se
///   consume y sigue su navegación de foco habitual.
/// - **Enter**: envía el snippet, EXCEPTO con la lista abierta y selección
///   activamente navegada (↑/↓ o hover), caso en el que acepta la selección.
/// - **Esc**: cierra ghost/lista sin borrar texto ni enviar (se reabren al
///   cambiar el token).
/// - **↑/↓**: navegan la lista si está abierta; con ella cerrada, el
///   historial de la sesión (comportamiento previo).
///
/// El gating lo aplica el llamante con el mismo `add_enabled_ui` que la
/// franja de filtros (`rhai_console_ready`): sin `Ready`, fila inerte y
/// atenuada. Aquí `ready` además corta la intercepción de teclas y el
/// pintado de ghost/lista (el ámbito deshabilitado no basta: `consume_key`
/// seguiría consumiendo con un foco anterior registrado). Al volver a
/// `Ready`, borrador e historial están intactos (deshabilitar no limpia).
fn console_input_row(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let ready = rhai_console_ready(app.status);
    ensure_console_candidates(app);

    // Línea divisoria sobre la fila, como la de la franja de filtros.
    let y = ui.cursor().top();
    ui.painter().hline(
        ui.max_rect().x_range(),
        y,
        egui::Stroke::new(1.0, crate::editor::theme::METRICS_BORDER),
    );

    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            top: CONSOLE_ROW_MARGIN_Y,
            bottom: CONSOLE_ROW_MARGIN_Y,
        })
        .show(ui, |ui| {
            // Teclado del campo, antes de pintarlo (con su cursor del
            // frame anterior): si el `TextEdit` viera ↑/↓/Tab primero,
            // moverían cursor/foco y pelearían con la sugerencia.
            let mut navigated = false;
            if console_row_active(ready, app.rhai_console_focused) {
                let cursor = console_cursor_byte(
                    ui.ctx(),
                    app.rhai_console_field_id,
                    &app.rhai_console_input,
                );
                let suggestion = console_suggestion(
                    &app.rhai_console_input,
                    cursor,
                    &app.rhai_console_candidates,
                );
                refresh_completion_state(app, &suggestion);
                let suppressed = completion_suppressed(app, &suggestion);
                let popup_open = suggestion.popup_open && !suppressed;
                let ghost_open = suggestion.ghost.is_some() && !suppressed;
                let selected_candidate = app
                    .rhai_console_completion_index
                    .and_then(|index| suggestion.filtered.get(index).copied());

                if (popup_open || ghost_open)
                    && ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    })
                {
                    app.rhai_console_completion_suppressed = Some(suggestion.token.clone());
                    app.rhai_console_completion_active = false;
                } else if ghost_open
                    && let Some(candidate_index) = suggestion.ghost_candidate
                    && ui
                        .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
                {
                    accept_console_candidate(ui, app, candidate_index);
                } else if popup_open
                    && let Some(candidate_index) = selected_candidate
                    && ui
                        .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
                {
                    accept_console_candidate(ui, app, candidate_index);
                } else if ui.input(|input| input.key_pressed(egui::Key::ArrowUp)) {
                    ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
                    });
                    match console_arrow_action(popup_open, false) {
                        ConsoleArrowAction::CompleteUp => {
                            app.rhai_console_completion_index = completion_move(
                                app.rhai_console_completion_index,
                                suggestion.filtered.len(),
                                false,
                            );
                            app.rhai_console_completion_active = true;
                            navigated = true;
                        }
                        ConsoleArrowAction::HistoryUp => rhai_history_prev(app),
                        _ => {}
                    }
                } else if ui.input(|input| input.key_pressed(egui::Key::ArrowDown)) {
                    ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                    });
                    match console_arrow_action(popup_open, true) {
                        ConsoleArrowAction::CompleteDown => {
                            app.rhai_console_completion_index = completion_move(
                                app.rhai_console_completion_index,
                                suggestion.filtered.len(),
                                true,
                            );
                            app.rhai_console_completion_active = true;
                            navigated = true;
                        }
                        ConsoleArrowAction::HistoryDown => rhai_history_next(app),
                        _ => {}
                    }
                }

                // Enter con selección activa de lista acepta en vez de
                // enviar (se consume aquí; el envío de abajo no lo ve).
                if enter_accepts_completion(popup_open, app.rhai_console_completion_active)
                    && let Some(candidate_index) = selected_candidate
                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    && ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    })
                {
                    accept_console_candidate(ui, app, candidate_index);
                }
            }

            let mut field_rect = egui::Rect::NOTHING;
            ui.horizontal(|ui| {
                let width =
                    (ui.available_width() - CONSOLE_SEND_WIDTH - ui.spacing().item_spacing.x)
                        .max(80.0);
                let hint = format!(
                    "{} — engine.damage_life(\"life\", 25.0)",
                    tr(locale, "Rhai console")
                );
                let field = ui_kit::text_field_with_id_salt_sized_height(
                    ui,
                    width,
                    CONSOLE_FIELD_HEIGHT,
                    &mut app.rhai_console_input,
                    &hint,
                    "editor_rhai_console_input",
                );
                field_rect = field.rect;
                // Enter confirma y pierde foco en un `TextEdit` de una
                // línea (mismo patrón que el composer del asistente):
                // se detecta con `lost_focus` + la tecla, y el campo
                // recupera el foco para encadenar comandos. (El Enter
                // consumido arriba para aceptar una selección no llega.)
                let mut submit =
                    field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                let can_submit = ready && !app.rhai_console_input.trim().is_empty();
                if ui_kit::modal_button(
                    ui,
                    egui_phosphor::regular::PAPER_PLANE_TILT,
                    tr(locale, "Send"),
                    ui_kit::ModalButtonStyle::Primary,
                    CONSOLE_SEND_WIDTH,
                    can_submit,
                ) {
                    submit = true;
                }
                app.rhai_console_focused = field.has_focus();
                app.rhai_console_field_id = Some(field.id);
                if submit {
                    submit_rhai_console(app);
                    field.request_focus();
                    app.rhai_console_focused = true;
                }
            });

            // Ghost + lista con el texto/cursor ya actualizados por el
            // widget en este frame. Solo con foco en el campo y motor
            // listo: sin `Ready` no aparece ninguna sugerencia.
            if console_row_active(ready, app.rhai_console_focused) {
                let cursor = console_cursor_byte(
                    ui.ctx(),
                    app.rhai_console_field_id,
                    &app.rhai_console_input,
                );
                let suggestion = console_suggestion(
                    &app.rhai_console_input,
                    cursor,
                    &app.rhai_console_candidates,
                );
                refresh_completion_state(app, &suggestion);
                // Foco: con sugerencia aceptable por Tab, se bloquea el Tab
                // en el filtro del campo ANTES del siguiente `begin_pass`
                // (el `TextEdit` ya fijó el suyo durante el dibujado; este
                // valor manda al empezar el frame siguiente, que es cuando
                // `Focus` lee el filtro del widget enfocado). Sin
                // sugerencia, Tab vuelve a navegar el foco como siempre.
                let suppressed = completion_suppressed(app, &suggestion);
                let tab_locked = tab_locks_focus(
                    suggestion.ghost.is_some() && !suppressed,
                    suggestion.popup_open && !suppressed,
                );
                if let Some(field_id) = app.rhai_console_field_id {
                    ui.ctx().memory_mut(|memory| {
                        memory.set_focus_lock_filter(field_id, console_focus_filter(tab_locked));
                    });
                }
                if !suppressed {
                    if let Some(ghost) = &suggestion.ghost {
                        paint_console_ghost(ui, field_rect, &app.rhai_console_input, cursor, ghost);
                    }
                    if suggestion.popup_open {
                        let dot_x = console_dot_screen_x(
                            ui,
                            field_rect,
                            &app.rhai_console_input,
                            suggestion.token_start,
                            &suggestion.token,
                        );
                        console_completion_popup(
                            ui,
                            app,
                            field_rect,
                            &suggestion,
                            navigated,
                            dot_x,
                        );
                    }
                }
            }
        });
}

/// Origen del texto dentro del campo (margen izquierdo del catálogo y
/// margen vertical que centra la fila; ver `text_field_margin_y` en
/// `rai-engine-ui`, la misma fn que usa el widget para dibujar).
fn console_text_origin(field_rect: egui::Rect, line_height: f32) -> egui::Pos2 {
    egui::pos2(
        field_rect.left() + 8.0,
        field_rect.top()
            + f32::from(ui_kit::text_field_margin_y(
                field_rect.height(),
                line_height,
            )),
    )
}

/// ¿Debe Tab quedar bloqueado por el campo (no mover el foco a Enviar)?
/// Solo cuando Tab aceptaría algo: ghost visible o lista abierta.
fn tab_locks_focus(ghost_visible: bool, popup_open: bool) -> bool {
    ghost_visible || popup_open
}

/// Filtro de foco del campo: el del propio `TextEdit` (flechas capturadas,
/// Esc libre) más el bloqueo de Tab decidido arriba. Con `tab: true`,
/// `Focus::begin_pass` no anota dirección al pulsar Tab y el campo no se
/// rinde al dibujarse — `consume_key` por sí solo llega tarde para el foco.
fn console_focus_filter(tab_locked: bool) -> egui::EventFilter {
    egui::EventFilter {
        tab: tab_locked,
        horizontal_arrows: true,
        vertical_arrows: true,
        escape: false,
    }
}

/// Galley de una línea del texto del campo, construido como el que el
/// `TextEdit` pinta (misma fuente `FontSelection::Default`, mismo
/// `line_height` por sección, sin wrap): las posiciones de cursor dentro de
/// él son las posiciones reales sobre el campo.
fn console_field_galley(
    ui: &egui::Ui,
    text: &str,
    font_id: &egui::FontId,
    line_height: f32,
) -> std::sync::Arc<egui::text::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_string(),
        font_id.clone(),
        crate::editor::theme::TEXT,
    );
    job.halign = egui::Align::Min;
    job.keep_trailing_whitespace = true;
    for section in &mut job.sections {
        section.format.line_height = Some(line_height);
    }
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// X en pantalla del `.` del token actual, desde el mismo galley que usa el
/// ghost: origen del texto del campo + posición del carácter punto. Es el
/// anclaje horizontal del popup de autocompletado (nace en el punto, no en
/// el borde del campo). Misma limitación de scroll horizontal que el ghost.
fn console_dot_screen_x(
    ui: &egui::Ui,
    field_rect: egui::Rect,
    text: &str,
    token_start: usize,
    token: &str,
) -> f32 {
    let font_id = egui::FontSelection::Default.resolve(ui.style());
    let line_height =
        ui.fonts_mut(|fonts| fonts.row_height(&font_id)) + ui.spacing().extra_text_line_spacing;
    let galley = console_field_galley(ui, text, &font_id, line_height);
    let origin = console_text_origin(field_rect, line_height);
    let dot_byte = token_start + token.find('.').unwrap_or(0);
    let char_index = text[..dot_byte.min(text.len())].chars().count();
    let dot_rect = galley.pos_from_cursor(egui::text::CCursor::new(char_index));
    origin.x + dot_rect.min.x
}

/// Pinta el sufijo fantasma tras el cursor (cursor al final, garantizado por
/// `console_suggestion`) con un galley construido como el del propio campo
/// (misma fuente `FontSelection::Default`, mismo `line_height`), anclado en
/// el origen del texto + la posición del cursor en el galley real del texto
/// completo: fuente, fila y línea base coinciden por construcción.
fn paint_console_ghost(
    ui: &egui::Ui,
    field_rect: egui::Rect,
    text: &str,
    cursor: usize,
    ghost: &str,
) {
    let font_id = egui::FontSelection::Default.resolve(ui.style());
    let line_height =
        ui.fonts_mut(|fonts| fonts.row_height(&font_id)) + ui.spacing().extra_text_line_spacing;

    let full_galley = console_field_galley(ui, text, &font_id, line_height);
    let char_index = text[..cursor].chars().count();
    let cursor_rect = full_galley.pos_from_cursor(egui::text::CCursor::new(char_index));
    let origin = console_text_origin(field_rect, line_height);
    let cursor_global_x = origin.x + cursor_rect.min.x;
    // Con la línea scrolleada el offset interno del widget no es legible
    // (`text_offset` es privado): si el cursor ya cae fuera del campo, el
    // ghost no se pinta en vez de salir desplazado (limitación conocida).
    if cursor_global_x > field_rect.right() {
        return;
    }

    let ghost_color = crate::editor::theme::TEXT_MUTED.linear_multiply(CONSOLE_GHOST_ALPHA);
    let mut ghost_job =
        egui::text::LayoutJob::simple_singleline(ghost.to_string(), font_id, ghost_color);
    ghost_job.halign = egui::Align::Min;
    for section in &mut ghost_job.sections {
        section.format.line_height = Some(line_height);
    }
    let ghost_galley = ui.fonts_mut(|fonts| fonts.layout_job(ghost_job));
    // Misma convención que el builder del `TextEdit` al pintar su galley:
    // `pos` menos el `rect.left()` del galley, para que el primer glifo
    // arranque exactamente en la x del cursor.
    let pos = egui::pos2(
        cursor_global_x - ghost_galley.rect.left(),
        origin.y + cursor_rect.min.y - ghost_galley.rect.min.y,
    );
    ui.painter().galley(pos, ghost_galley, ghost_color);
}

/// Hueco entre el borde inferior del popup y el borde superior del campo.
const CONSOLE_POPUP_GAP: f32 = 6.0;

/// Margen mínimo del popup contra los bordes de la ventana del editor.
const CONSOLE_POPUP_SCREEN_MARGIN: f32 = 4.0;

/// Texto visible de una fila del completador: solo el miembro
/// (`damage_life`), sin el namespace. El label interno y la inserción al
/// aceptar siguen siendo la cadena completa (`engine.damage_life`).
fn completion_display_label(label: &str) -> &str {
    label.strip_prefix("engine.").unwrap_or(label)
}

/// Geometría del popup (pura): nace en la X del `.` hacia la derecha y el
/// borde inferior queda SIEMPRE sobre el campo (`field_top - gap`), creciendo
/// hacia arriba; si el alto deseado no cabe hasta el borde de la ventana, se
/// recorta por arriba. Devuelve posición y alto efectivo. Único clamp
/// horizontal: que quepa entero en la ventana, desplazando a la izquierda
/// solo lo necesario (nunca más allá del margen izquierdo).
fn console_popup_geometry(
    dot_x: f32,
    field_top: f32,
    desired_height: f32,
    popup_width: f32,
    screen_rect: egui::Rect,
) -> (egui::Pos2, f32) {
    let y_bottom = field_top - CONSOLE_POPUP_GAP;
    let y = (y_bottom - desired_height).max(screen_rect.top() + CONSOLE_POPUP_SCREEN_MARGIN);
    let effective_height = (y_bottom - y).max(0.0);
    let min_x = screen_rect.left() + CONSOLE_POPUP_SCREEN_MARGIN;
    let max_x = (screen_rect.right() - CONSOLE_POPUP_SCREEN_MARGIN - popup_width).max(min_x);
    let x = dot_x.clamp(min_x, max_x);
    (egui::pos2(x, y), effective_height)
}

/// Lista de candidatos que nace en el `.` del token hacia la derecha y crece
/// hacia arriba desde el campo (nunca hacia abajo: si no cabe hasta el borde
/// de la ventana se recorta por arriba con scroll interno), con scroll si el
/// catálogo es largo. No captura el foco de teclado: hover resalta/activa y
/// click acepta, pero ↑/↓/Tab/Enter siguen gobernados por el campo. Estilo
/// solo con tokens del tema.
fn console_completion_popup(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    field_rect: egui::Rect,
    suggestion: &ConsoleSuggestion,
    navigated: bool,
    dot_x: f32,
) {
    let content_width = (field_rect.width().min(CONSOLE_POPUP_MAX_WIDTH) - 14.0).max(120.0);
    let popup_width = content_width + 14.0;
    let desired_height = ((suggestion.filtered.len() as f32) * CONSOLE_POPUP_ITEM_HEIGHT + 12.0)
        .min(CONSOLE_POPUP_MAX_HEIGHT);
    let (pos, effective_height) = console_popup_geometry(
        dot_x,
        field_rect.top(),
        desired_height,
        popup_width,
        ui.ctx().content_rect(),
    );
    let (x, y) = (pos.x, pos.y);

    let mut clicked: Option<usize> = None;
    egui::Area::new(egui::Id::new("editor_rhai_console_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(x, y))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(crate::editor::theme::SIDEBAR_BG)
                .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
                .corner_radius(6)
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_width(content_width);
                    egui::ScrollArea::vertical()
                        // Alto efectivo ya recortado por arriba contra la
                        // ventana: el borde inferior nunca pasa del campo.
                        .max_height((effective_height - 12.0).max(0.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (position, &candidate_index) in
                                suggestion.filtered.iter().enumerate()
                            {
                                let candidate = &app.rhai_console_candidates[candidate_index];
                                let highlighted =
                                    app.rhai_console_completion_index == Some(position);
                                let display = completion_display_label(&candidate.label);
                                let label = if candidate.is_function {
                                    format!("{display}(")
                                } else {
                                    display.to_string()
                                };
                                let response = egui::Frame::new()
                                    .fill(if highlighted {
                                        crate::editor::theme::ACCENT
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    })
                                    .corner_radius(4)
                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.set_width((content_width - 12.0).max(80.0));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(label).monospace().size(12.5).color(
                                                    if highlighted {
                                                        crate::editor::theme::TEXT_ON_WHITE
                                                    } else {
                                                        crate::editor::theme::TEXT
                                                    },
                                                ),
                                            )
                                            .sense(egui::Sense::click()),
                                        )
                                    })
                                    .inner;
                                if response.hovered() {
                                    app.rhai_console_completion_index = Some(position);
                                    app.rhai_console_completion_active = true;
                                }
                                if highlighted && navigated {
                                    ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
                                }
                                if response.clicked() {
                                    clicked = Some(candidate_index);
                                }
                            }
                        });
                });
        });

    if let Some(candidate_index) = clicked {
        accept_console_candidate(ui, app, candidate_index);
    }
}

/// Envía el borrador al motor como `eval_rhai_snippet`, lo registra como
/// línea `>` en la propia consola y guarda la entrada en el historial. El
/// resultado (o el error) vuelve como evento del motor y se pinta como la
/// línea siguiente. Sin motor listo no se envía ni se registra nada.
fn submit_rhai_console(app: &mut EditorApp) {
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
fn rhai_history_prev(app: &mut EditorApp) {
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
fn rhai_history_next(app: &mut EditorApp) {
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

/// Franja superior: capas activas para la consola y el stderr del motor.
///
/// La franja se reparte en tres zonas dentro de todo el ancho disponible:
/// el título a la izquierda, los filtros centrados y el check de métricas
/// pegado a la derecha.
fn log_layer_strip(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let is_3d = app.cli.context.is_3d();

    let title = tr(locale, "Log filters");
    let metrics = tr(locale, "Usage metrics");
    #[cfg(feature = "profiling")]
    let profiling = tr(locale, "Profiler");
    // `.strong()` no funciona aquí: el tema registra la negrita como familia
    // propia (`rai-bold`), no como estilo Bold de la familia proporcional.
    let title_font = bold_font(12.0);
    let layers: Vec<LogLayer> = LogLayer::ALL
        .iter()
        .copied()
        .filter(|layer| layer_visible(is_3d, *layer))
        .collect();

    egui::Frame::new()
        .fill(crate::editor::theme::ACCORDION_HEADER_BG)
        .inner_margin(egui::Margin::symmetric(14, 3))
        .show(ui, |ui| {
            const CHECK_SPACING: f32 = 10.0;

            let strip = Rect::from_min_size(
                ui.cursor().min,
                egui::vec2(ui.available_width(), LOG_STRIP_HEIGHT),
            );

            // Medimos cada zona para repartir el ancho sin recortar textos.
            let title_w = text_width(
                ui,
                WidgetText::from(RichText::new(title).font(title_font.clone())),
                TextStyle::Body,
            ) + 8.0
                + LOG_LEVEL_WIDTH
                + 8.0;
            let metrics_w = text_width(
                ui,
                WidgetText::from(RichText::new(metrics).size(10.5)),
                TextStyle::Body,
            ) + ui.spacing().icon_width
                + 8.0;
            // With profiling, the right zone also holds the Profiler check.
            #[cfg(feature = "profiling")]
            let metrics_w = metrics_w
                + text_width(
                    ui,
                    WidgetText::from(RichText::new(profiling).size(10.5)),
                    TextStyle::Body,
                )
                + ui.spacing().icon_width
                + 8.0
                + CHECK_SPACING;
            let checks_w: f32 = layers
                .iter()
                .map(|layer| {
                    text_width(
                        ui,
                        WidgetText::from(RichText::new(layer_label(locale, *layer)).size(10.5)),
                        TextStyle::Body,
                    ) + ui.spacing().icon_width
                })
                .sum::<f32>()
                + (layers.len().saturating_sub(1) as f32) * CHECK_SPACING;

            let title_w = title_w.min(strip.width() * 0.3);
            let metrics_w = metrics_w.min(strip.width() * 0.3);
            let title_rect = Rect::from_min_size(strip.min, egui::vec2(title_w, strip.height()));
            let metrics_rect = Rect::from_min_size(
                egui::pos2(strip.right() - metrics_w, strip.top()),
                egui::vec2(metrics_w, strip.height()),
            );
            let checks_rect = Rect::from_min_size(
                egui::pos2(title_rect.right(), strip.top()),
                egui::vec2(
                    (metrics_rect.left() - title_rect.right()).max(0.0),
                    strip.height(),
                ),
            );

            // Checks centrados en el espacio sobrante (con wrap en ventanas estrechas).
            let mut checks_child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(checks_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            checks_child.spacing_mut().item_spacing = egui::vec2(CHECK_SPACING, 2.0);
            if checks_w < checks_rect.width() {
                // Centramos el grupo respecto a toda la franja, sin invadir el botón.
                let desired_left = strip.center().x - checks_w * 0.5;
                let space =
                    (desired_left - checks_rect.left()).clamp(0.0, checks_rect.width() - checks_w);
                checks_child.add_space(space);
            }
            checks_child.horizontal_wrapped(|ui| {
                for &layer in &layers {
                    let mut enabled = app.log_layers.contains(layer);
                    let response = ui_kit::check_value(
                        ui,
                        &mut enabled,
                        RichText::new(layer_label(locale, layer))
                            .font(bold_font(10.5))
                            .color(crate::editor::theme::TEXT_MUTED),
                        layer_hint(locale, layer),
                    );
                    if response.changed() {
                        app.log_layers.set(layer, enabled);
                        rai_engine_core::logging::set_layers(app.log_layers);
                        // El mismo check deja la validación para el próximo arranque:
                        // la capa no se puede cambiar con la `VkInstance` ya creada.
                        if layer == LogLayer::Vulkan {
                            app.set_vulkan_validation(enabled);
                        }
                        // Rehace la consola desde el historial con el nuevo filtro.
                        app.rebuild_log_view();
                    }
                }
            });
            let content_h = checks_child.min_rect().height().max(strip.height());
            drop(checks_child);

            // Título a la izquierda, con fuente algo mayor en negrita, y el
            // selector de nivel justo al lado.
            {
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_size(
                            title_rect.min,
                            egui::vec2(title_rect.width(), content_h),
                        ))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                child.label(
                    RichText::new(title)
                        .font(title_font)
                        .color(crate::editor::theme::TEXT_MUTED),
                );
                child.add_space(8.0);
                // Menos relleno interno y texto en negrita, como el resto de la barra.
                child.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
                child
                    .style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Button, bold_font(13.0));
                let mut level_key = app.log_verbosity.key();
                if ui_kit::combo_text(
                    &mut child,
                    "log-verbosity",
                    LOG_LEVEL_WIDTH,
                    &LOG_LEVELS,
                    &mut level_key,
                ) && let Some(level) = LogVerbosity::from_key(level_key)
                {
                    app.log_verbosity = level;
                    rai_engine_core::logging::set_verbosity(level);
                    // El selector también rehace la vista desde el historial.
                    app.rebuild_log_view();
                }
            }

            // Check de métricas en el extremo derecho (donde estaba el botón de copia).
            {
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_size(
                            metrics_rect.min,
                            egui::vec2(metrics_rect.width(), content_h),
                        ))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                let mut show_metrics = app.show_metrics;
                let response = ui_kit::check_value(
                    &mut child,
                    &mut show_metrics,
                    RichText::new(metrics)
                        .font(bold_font(10.5))
                        .color(crate::editor::theme::TEXT_MUTED),
                    tr(locale, "Usage metrics over the engine viewport"),
                );
                if response.changed() {
                    app.show_metrics = show_metrics;
                }
                #[cfg(feature = "profiling")]
                {
                    child.spacing_mut().item_spacing.x = CHECK_SPACING;
                    let mut show_profiling = app.show_profiling;
                    let response = ui_kit::check_value(
                        &mut child,
                        &mut show_profiling,
                        RichText::new(profiling)
                            .font(bold_font(10.5))
                            .color(crate::editor::theme::TEXT_MUTED),
                        tr(locale, "Puffin profiling panel (editor scopes only)"),
                    );
                    if response.changed() {
                        app.show_profiling = show_profiling;
                    }
                }
            }

            // El fondo de la franja cubre todo el ancho y toda la altura usada.
            ui.allocate_rect(
                Rect::from_min_size(strip.min, egui::vec2(strip.width(), content_h)),
                egui::Sense::hover(),
            );
        });

    let y = ui.cursor().top();
    ui.painter().hline(
        ui.max_rect().x_range(),
        y,
        egui::Stroke::new(1.0, crate::editor::theme::METRICS_BORDER),
    );
}

/// Fuente en negrita del tema (registrada como familia propia en `theme::apply`).
fn bold_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("rai-bold".into()))
}

/// Ancho de un texto con la fuente indicada, sin envolver.
fn text_width(ui: &egui::Ui, text: WidgetText, fallback: TextStyle) -> f32 {
    text.into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        fallback,
    )
    .size()
    .x
}

/// El check de escena corresponde solo al motor activo. `Debug` (`Runtime`),
/// `Play keys` y `Assets` no tienen check: los dos primeros dependen del nivel y
/// los recursos se registran siempre.
fn layer_visible(is_3d: bool, layer: LogLayer) -> bool {
    match layer {
        LogLayer::World3d => is_3d,
        LogLayer::World2d => !is_3d,
        LogLayer::Runtime | LogLayer::PlayKeys | LogLayer::Assets => false,
        _ => true,
    }
}

fn layer_label(locale: crate::editor::cli::Locale, layer: LogLayer) -> &'static str {
    match layer {
        LogLayer::Engine => tr(locale, "Engine"),
        LogLayer::Editor => tr(locale, "Editor"),
        LogLayer::Loading => tr(locale, "Loading"),
        LogLayer::World3d => tr(locale, "3D scene"),
        LogLayer::World2d => tr(locale, "2D scene"),
        LogLayer::Physics => tr(locale, "Physics"),
        LogLayer::Plugins => tr(locale, "Plugins"),
        LogLayer::Assets => tr(locale, "Assets"),
        LogLayer::Runtime => tr(locale, "Debug"),
        LogLayer::Vulkan => tr(locale, "Vulkan"),
        LogLayer::PlayKeys => tr(locale, "Play keys"),
    }
}

fn layer_hint(locale: crate::editor::cli::Locale, layer: LogLayer) -> &'static str {
    match layer {
        LogLayer::Engine => tr(locale, "Engine start, stop and errors"),
        LogLayer::Editor => tr(locale, "Editor scenes, entities and actions"),
        LogLayer::Loading => tr(locale, "Project and scene loading progress"),
        LogLayer::World3d => tr(
            locale,
            "3D scene: models, lights, shadows, reflections and render",
        ),
        LogLayer::World2d => tr(locale, "2D scene: sprites, backgrounds, camera and drawing"),
        LogLayer::Physics => tr(locale, "Bodies, collisions and triggers"),
        LogLayer::Plugins => tr(
            locale,
            "Plugin logs: world generation and installed plugins",
        ),
        LogLayer::Assets => tr(locale, "Loaded assets and internal lists (noisy)"),
        LogLayer::Runtime => tr(
            locale,
            "Debug: metrics, selection, play and internal events (noisy)",
        ),
        LogLayer::Vulkan => tr(
            locale,
            "Vulkan: validation, device, pipelines and allocations (noisy)",
        ),
        LogLayer::PlayKeys => tr(locale, "Key presses during play (very noisy)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_engine_shows_only_its_scene_layer() {
        assert!(layer_visible(true, LogLayer::World3d));
        assert!(!layer_visible(true, LogLayer::World2d));
        assert!(layer_visible(false, LogLayer::World2d));
        assert!(!layer_visible(false, LogLayer::World3d));
        assert!(layer_visible(true, LogLayer::Engine));
        assert!(layer_visible(false, LogLayer::Editor));
        // Sin check: las teclas y el antiguo «Debug» dependen del nivel; los
        // recursos se registran siempre.
        assert!(!layer_visible(true, LogLayer::PlayKeys));
        assert!(!layer_visible(false, LogLayer::PlayKeys));
        assert!(!layer_visible(true, LogLayer::Runtime));
        assert!(!layer_visible(false, LogLayer::Runtime));
        assert!(!layer_visible(true, LogLayer::Assets));
        assert!(!layer_visible(false, LogLayer::Assets));
    }

    #[test]
    fn log_text_is_one_line_per_entry_with_error_prefix() {
        use crate::editor::app::LogEntry;
        let entries = [
            LogEntry {
                text: "listo".into(),
                is_error: false,
                layer: LogLayer::Editor,
                level: log::Level::Info,
            },
            LogEntry {
                text: "fallo".into(),
                is_error: true,
                layer: LogLayer::Editor,
                level: log::Level::Error,
            },
        ];
        let format = crate::editor::app::format_log_entries;
        assert_eq!(format(&entries), "listo\n[ERROR] fallo\n");
        assert_eq!(format(&[]), "");
    }

    #[test]
    fn long_lines_are_kept_whole_for_wrapping() {
        use crate::editor::app::LogEntry;
        let long = "x".repeat(4000);
        let entries = [LogEntry {
            text: long.clone(),
            is_error: false,
            layer: LogLayer::Editor,
            level: log::Level::Info,
        }];
        let out = crate::editor::app::format_log_entries(&entries);
        assert!(
            out.contains(&long),
            "el log debe conservar la línea completa"
        );
        assert_eq!(out, format!("{long}\n"));
    }

    #[test]
    fn copy_source_is_the_filtered_visible_text() {
        use crate::editor::app::EditorApp;
        use crate::editor::cli::Cli;

        let mut app = EditorApp::new(Cli::default());
        app.push_log_line("uno", log::Level::Info, LogLayer::Editor);
        app.push_log_line("dos", log::Level::Info, LogLayer::Physics);
        app.push_log_line("tres", log::Level::Debug, LogLayer::Editor);
        app.push_log("fallo", true);

        // Info + Editor: ni Physics (capa apagada) ni el Debug entran; el
        // error se muestra siempre. `console_text` es la cadena que se pinta
        // en el `TextEdit` y la que copia el botón: deben coincidir.
        app.log_layers.set(LogLayer::Editor, true);
        app.log_layers.set(LogLayer::Physics, false);
        app.log_verbosity = LogVerbosity::Info;
        app.rebuild_log_view();
        assert_eq!(console_text(&app), "uno\n[ERROR] fallo\n");

        // Debug suma las líneas Debug de las capas visibles.
        app.log_verbosity = LogVerbosity::Debug;
        app.rebuild_log_view();
        assert_eq!(console_text(&app), "uno\ntres\n[ERROR] fallo\n");

        // Sin capas visibles solo queda el error, como en pantalla.
        app.log_layers.set(LogLayer::Editor, false);
        app.rebuild_log_view();
        assert_eq!(console_text(&app), "[ERROR] fallo\n");
    }

    #[test]
    fn rhai_console_history_walks_and_restores_draft() {
        use crate::editor::app::EditorApp;
        use crate::editor::cli::Cli;

        let mut app = EditorApp::new(Cli::default());
        app.rhai_console_history = vec!["uno".to_string(), "dos".to_string()];
        app.rhai_console_input = "borrador".to_string();

        rhai_history_prev(&mut app);
        assert_eq!(app.rhai_console_input, "dos");
        rhai_history_prev(&mut app);
        assert_eq!(app.rhai_console_input, "uno");
        // Arriba en la primera entrada no hace nada.
        rhai_history_prev(&mut app);
        assert_eq!(app.rhai_console_input, "uno");

        rhai_history_next(&mut app);
        assert_eq!(app.rhai_console_input, "dos");
        // Pasar la última restaura el borrador guardado.
        rhai_history_next(&mut app);
        assert_eq!(app.rhai_console_input, "borrador");
        assert_eq!(app.rhai_console_history_index, None);
    }

    #[test]
    fn rhai_console_submit_sends_snippet_and_echoes_line() {
        use crate::editor::app::{EditorApp, EditorStatus};
        use crate::editor::cli::Cli;

        let mut app = EditorApp::new(Cli::default());
        app.rhai_console_input = "engine.damage_life(\"life\", 25.0)".to_string();
        // Sin motor listo no se envía ni se registra, y el borrador queda
        // intacto (deshabilitada ≠ limpiada): al llegar a Ready se envía tal cual.
        submit_rhai_console(&mut app);
        assert!(app.pending_engine.borrow().is_empty());
        assert!(app.log_history.is_empty());
        assert_eq!(
            app.rhai_console_input, "engine.damage_life(\"life\", 25.0)",
            "el borrador debe conservarse mientras carga el motor"
        );

        app.status = EditorStatus::Ready;
        submit_rhai_console(&mut app);
        assert!(app.rhai_console_input.is_empty());
        assert_eq!(app.rhai_console_history.len(), 1);
        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 1);
        assert_eq!(
            pending[0].get("cmd").and_then(serde_json::Value::as_str),
            Some("eval_rhai_snippet")
        );
        assert_eq!(
            pending[0].get("source").and_then(serde_json::Value::as_str),
            Some("engine.damage_life(\"life\", 25.0)")
        );
        drop(pending);
        assert!(
            app.log_history
                .iter()
                .any(|entry| entry.text == "[Consola] > engine.damage_life(\"life\", 25.0)"),
            "la línea enviada debe quedar en la consola"
        );

        // La respuesta del motor se pinta como línea siguiente.
        app.log_engine_event(&serde_json::json!({
            "event": "rhai_snippet_result",
            "value": "75",
        }));
        assert!(
            app.log_history
                .iter()
                .any(|entry| entry.text == "[Consola] => 75"),
            "el valor devuelto debe pintar su línea"
        );
        app.log_engine_event(&serde_json::json!({
            "event": "rhai_snippet_result",
            "error": "Error compilando en consola Rhai: boom",
        }));
        assert!(
            app.log_history.iter().any(|entry| entry.is_error
                && entry.text == "[Consola] Error compilando en consola Rhai: boom"),
            "el error debe pintar línea de error"
        );
    }

    #[test]
    fn rhai_console_row_blocked_until_ready() {
        use crate::editor::app::{EditorApp, EditorStatus};
        use crate::editor::cli::Cli;

        // Misma condición que la franja de filtros: solo Ready habilita.
        assert!(rhai_console_ready(EditorStatus::Ready));
        assert!(!rhai_console_ready(EditorStatus::Starting));
        assert!(!rhai_console_ready(EditorStatus::Error));

        // Sin Ready no hay actividad de la fila ni con foco anterior
        // registrado (nada de tecleo/ghost/lista durante la carga).
        assert!(!console_row_active(false, true));
        assert!(!console_row_active(true, false));
        assert!(console_row_active(true, true));

        // Borrador e historial sobreviven al periodo deshabilitado.
        let mut app = EditorApp::new(Cli::default());
        app.rhai_console_input = "engine.dam".to_string();
        app.rhai_console_history = vec!["engine.life(\"life\")".to_string()];
        app.rhai_console_focused = true;
        assert!(!console_row_active(
            rhai_console_ready(app.status),
            app.rhai_console_focused
        ));
        submit_rhai_console(&mut app);
        assert_eq!(app.rhai_console_input, "engine.dam");
        assert_eq!(app.rhai_console_history.len(), 1);
        assert!(app.pending_engine.borrow().is_empty());
    }

    /// Regresión del panel que crecía solo: el contenido debe llenar el
    /// panel EXACTAMENTE (franja + logs + fila == alto del panel), porque
    /// `Panel::bottom` persiste el rect del contenido como tamaño para el
    /// frame siguiente — cualquier exceso se suma frame a frame. Réplica
    /// headless del panel de `frame.rs` con `show()` real, 8 frames.
    #[test]
    fn log_panel_height_is_stable_across_frames() {
        use crate::editor::app::{EditorApp, EditorStatus};
        use crate::editor::cli::Cli;

        for (with_logs, default_size) in [(false, 240.0), (true, 240.0), (true, 120.0)] {
            let ctx = egui::Context::default();
            rai_engine_ui::theme::apply(&ctx);
            let mut app = EditorApp::new(Cli::default());
            app.status = EditorStatus::Ready;
            if with_logs {
                for i in 0..5 {
                    app.push_log(format!("[Motor] línea {i}"), false);
                }
            }
            let mut heights = Vec::new();
            for _ in 0..8 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1200.0, 800.0),
                    )),
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    let resp = egui::Panel::bottom("editor_log_console")
                        .default_size(default_size)
                        .size_range(120.0..=560.0)
                        .resizable(true)
                        .show_separator_line(false)
                        .frame(egui::Frame::new().fill(crate::editor::theme::LOG_BG))
                        .show(ui, |ui| {
                            show(ui, &mut app);
                        });
                    heights.push(resp.response.rect.height());
                    let _central = egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ui, |_ui| {});
                })
                .drop_without_applying_deltas();
            }
            assert!(
                heights.iter().all(|height| *height == heights[0]),
                "panel drifted (logs={with_logs}, default={default_size}): {heights:?}"
            );
            assert_eq!(
                heights[0], default_size,
                "content must fill the panel exactly (logs={with_logs})"
            );
        }
    }

    #[test]
    fn console_scroll_height_fills_available_exactly() {
        // Descomposición fijada: márgenes de la fila (7+7) + campo/botón (30).
        assert_eq!(CONSOLE_INPUT_ROW_HEIGHT, 44.0);
        assert_eq!(
            CONSOLE_INPUT_ROW_HEIGHT,
            2.0 * f32::from(CONSOLE_ROW_MARGIN_Y) + CONSOLE_FIELD_HEIGHT
        );
        // Del mínimo del panel (120: 120 − franja 32 − margen inferior 7 = 81)
        // a un panel grande: scroll + fila == disponible, sin deriva.
        for available in [81.0, 201.0, 668.0] {
            assert_eq!(
                console_scroll_max_height(available) + CONSOLE_INPUT_ROW_HEIGHT,
                available,
                "available={available}"
            );
        }
    }

    /// Medición por piezas en un interior de 240px: la fila real ocupa
    /// exactamente la deducción y el total llena el interior sin exceso.
    #[test]
    fn console_row_fills_panel_exactly() {
        use crate::editor::app::{EditorApp, EditorStatus};
        use crate::editor::cli::Cli;

        let ctx = egui::Context::default();
        rai_engine_ui::theme::apply(&ctx);
        let mut app = EditorApp::new(Cli::default());
        app.status = EditorStatus::Ready;
        app.push_log("[Motor] línea".to_string(), false);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        let mut measures = (0.0, 0.0, 0.0);
        ctx.run_ui(input, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(1200.0, 240.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_min_height(ui.max_rect().height());
                    let y0 = ui.cursor().top();
                    log_layer_strip(ui, &mut app);
                    let y1 = ui.cursor().top();
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 14,
                            right: 14,
                            top: 0,
                            bottom: 7,
                        })
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            egui::ScrollArea::vertical()
                                .max_height(console_scroll_max_height(ui.available_height()))
                                .min_scrolled_height(0.0)
                                .auto_shrink([false, false])
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    ui.label("x");
                                });
                        });
                    let y2 = ui.cursor().top();
                    console_input_row(ui, &mut app);
                    let y3 = ui.cursor().top();
                    measures = (y1 - y0, y2 - y1, y3 - y2);
                },
            );
        })
        .drop_without_applying_deltas();
        let (strip, logs_frame, row) = measures;
        assert_eq!(
            row, CONSOLE_INPUT_ROW_HEIGHT,
            "row must match the deduction"
        );
        assert_eq!(strip + logs_frame + row, 240.0, "content must fill exactly");
    }

    fn catalog3d() -> Vec<ConsoleCandidate> {
        rai_engine_core::scripting::console_completion_candidates(
            rai_engine_core::scripting::ScriptEngineProfile::Engine3d,
        )
    }

    fn candidate_by_label<'a>(
        catalog: &'a [ConsoleCandidate],
        label: &str,
    ) -> &'a ConsoleCandidate {
        catalog
            .iter()
            .find(|candidate| candidate.label == label)
            .expect("candidate exists")
    }

    #[test]
    fn console_token_extraction_at_cursor() {
        // Token completo hasta el cursor, desde su inicio.
        assert_eq!(console_token_at("en", 2), (0, "en".to_string()));
        assert_eq!(console_token_at("engine.", 7), (0, "engine.".to_string()));
        assert_eq!(
            console_token_at("engine.dam", 10),
            (0, "engine.dam".to_string())
        );
        // Cursor a mitad de palabra: el token es solo hasta el cursor y el
        // texto tras él queda fuera (sin ghost, ver abajo).
        let (start, token) = console_token_at("engine.damage", 10);
        assert_eq!((start, token.as_str()), (0, "engine.dam"));
        // Con prefijo previo: el token empieza tras el espacio.
        assert_eq!(
            console_token_at("x = engine.dam", 14),
            (4, "engine.dam".to_string())
        );
        // Tras `(` el token queda vacío (función recién aceptada).
        assert_eq!(console_token_at("engine.life(", 12), (12, String::new()));
        assert!(!console_cursor_in_string("engine.log(\"en", 11));
        assert!(console_cursor_in_string("engine.log(\"en", 14));
        assert!(!console_cursor_in_string("\"a\" + engine.dam", 16));
    }

    #[test]
    fn console_ghost_and_popup_from_real_catalog() {
        let catalog = catalog3d();
        // `en` → ghost «gine» del namespace, sin lista.
        let sugg = console_suggestion("en", 2, &catalog);
        assert_eq!(sugg.ghost.as_deref(), Some("gine"));
        assert_eq!(
            sugg.ghost_candidate.map(|i| catalog[i].label.as_str()),
            Some("engine")
        );
        assert!(!sugg.popup_open);

        // `engine.dam` → ghost de damage_life con `(` y lista filtrada a él.
        let sugg = console_suggestion("engine.dam", 10, &catalog);
        assert_eq!(sugg.ghost.as_deref(), Some("age_life("));
        assert!(sugg.popup_open);
        assert_eq!(sugg.filtered.len(), 1);
        assert_eq!(catalog[sugg.filtered[0]].label, "engine.damage_life");

        // Nombre completo de función: el ghost es solo el `(`.
        let sugg = console_suggestion("engine.damage_life", 18, &catalog);
        assert_eq!(sugg.ghost.as_deref(), Some("("));

        // `engine.` → sin ghost único, pero lista completa del perfil (>50).
        let sugg = console_suggestion("engine.", 7, &catalog);
        assert_eq!(sugg.ghost, None);
        assert!(sugg.popup_open);
        assert!(sugg.filtered.len() > 50, "filtered={}", sugg.filtered.len());
        let labels: Vec<&str> = sugg
            .filtered
            .iter()
            .map(|&i| catalog[i].label.as_str())
            .collect();
        assert!(labels.contains(&"engine.damage_life"));
        assert!(labels.contains(&"engine.life"));

        // Sin coincidencia: ni ghost ni lista.
        let sugg = console_suggestion("engine.zzz", 10, &catalog);
        assert_eq!(sugg.ghost, None);
        assert!(!sugg.popup_open);
        assert!(sugg.filtered.is_empty());
        let sugg = console_suggestion("hola", 4, &catalog);
        assert_eq!(sugg.ghost, None);
        assert!(!sugg.popup_open);

        // Texto tras el cursor (cursor a mitad): sin ghost, lista igual filtra.
        let sugg = console_suggestion("engine.damXYZ", 10, &catalog);
        assert_eq!(sugg.ghost, None);
        assert!(sugg.popup_open);
        assert_eq!(sugg.filtered.len(), 1);

        // Dentro de una cadena no hay sugerencia.
        let sugg = console_suggestion("engine.log(\"en", 14, &catalog);
        assert_eq!(sugg.ghost, None);
        assert!(!sugg.popup_open);
    }

    #[test]
    fn console_completion_acceptance_preserves_line() {
        let catalog = catalog3d();
        // Ghost `en` → `engine` (namespace sin paréntesis), cursor al final.
        let engine = candidate_by_label(&catalog, "engine");
        let (text, cursor) = apply_console_completion("en", 0, 2, engine);
        assert_eq!((text.as_str(), cursor), ("engine", 6));

        // Desde la lista: reemplaza solo el token hasta el cursor y deja el
        // resto de la línea intacto.
        let damage = candidate_by_label(&catalog, "engine.damage_life");
        let (text, cursor) = apply_console_completion("engine.damXYZ", 0, 10, damage);
        assert_eq!(text, "engine.damage_life(XYZ");
        assert_eq!(cursor, 19);

        // Con prefijo previo y sufijo: ambos se conservan.
        let (text, cursor) = apply_console_completion("x = engine.dam; y", 4, 14, damage);
        assert_eq!(text, "x = engine.damage_life(; y");
        assert_eq!(cursor, 4 + 19);
    }

    #[test]
    fn console_completion_keyboard_semantics() {
        // ↑/↓: lista si está abierta, historial si no (con wrap en la lista).
        assert_eq!(
            console_arrow_action(true, false),
            ConsoleArrowAction::CompleteUp
        );
        assert_eq!(
            console_arrow_action(true, true),
            ConsoleArrowAction::CompleteDown
        );
        assert_eq!(
            console_arrow_action(false, false),
            ConsoleArrowAction::HistoryUp
        );
        assert_eq!(
            console_arrow_action(false, true),
            ConsoleArrowAction::HistoryDown
        );
        assert_eq!(completion_move(Some(0), 3, false), Some(2));
        assert_eq!(completion_move(Some(2), 3, true), Some(0));
        assert_eq!(completion_move(None, 3, true), Some(0));
        assert_eq!(completion_move(None, 3, false), Some(2));
        assert_eq!(completion_move(Some(0), 0, true), None);

        // Enter: acepta solo con lista abierta y selección activa; si no,
        // envía (el envío real vive en `submit_rhai_console`, ya testeado).
        assert!(enter_accepts_completion(true, true));
        assert!(!enter_accepts_completion(true, false));
        assert!(!enter_accepts_completion(false, true));
        assert!(!enter_accepts_completion(false, false));
    }

    #[test]
    fn console_tab_lock_keeps_focus_only_when_accepting() {
        // Tab solo se bloquea cuando aceptaría algo (ghost o lista); sin
        // sugerencia, el foco sigue navegando entre widgets como siempre.
        assert!(tab_locks_focus(true, false));
        assert!(tab_locks_focus(false, true));
        assert!(tab_locks_focus(true, true));
        assert!(!tab_locks_focus(false, false));

        // El filtro conserva lo que el propio `TextEdit` captura (flechas)
        // y deja Esc libre como hasta ahora.
        let locked = console_focus_filter(true);
        assert!(locked.tab);
        assert!(locked.horizontal_arrows);
        assert!(locked.vertical_arrows);
        assert!(!locked.escape);
        let unlocked = console_focus_filter(false);
        assert!(!unlocked.tab);
        assert!(unlocked.vertical_arrows);
    }

    #[test]
    fn console_ghost_origin_matches_centered_field_row() {
        // Campo de 30px, fila de ~17.2px: origen del texto en
        // left+8 / top+margen redondeado (6) — misma fn que usa el widget
        // del catálogo, así la fila del ghost y la del texto coinciden.
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(300.0, 30.0));
        let origin = console_text_origin(rect, 17.2);
        assert_eq!(origin, egui::pos2(108.0, 56.0));
        // A 26px el margen es el histórico (4).
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 26.0));
        assert_eq!(console_text_origin(rect, 17.2), egui::pos2(8.0, 4.0));
    }

    #[test]
    fn completion_display_label_hides_namespace_prefix() {
        // La fila muestra solo el miembro; la inserción sigue completa.
        assert_eq!(
            completion_display_label("engine.damage_life"),
            "damage_life"
        );
        assert_eq!(completion_display_label("engine.life"), "life");
        assert_eq!(
            completion_display_label("engine.add_particle_emitter"),
            "add_particle_emitter"
        );
        // Sin el prefijo `engine.`, intacto.
        assert_eq!(completion_display_label("engine"), "engine");
        assert_eq!(completion_display_label("damage_life"), "damage_life");
        assert_eq!(completion_display_label("other.thing"), "other.thing");
    }

    #[test]
    fn console_popup_geometry_anchors_at_dot_growing_upward() {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 800.0));
        // Caso normal: nace en la X del punto y el borde inferior queda
        // 6px sobre el campo, creciendo hacia arriba.
        let (pos, height) = console_popup_geometry(200.0, 700.0, 176.0, 300.0, screen);
        assert_eq!(pos.x, 200.0);
        assert_eq!(height, 176.0);
        assert_eq!(pos.y + height, 700.0 - CONSOLE_POPUP_GAP);

        // Punto cerca del borde derecho: se desplaza a la izquierda solo
        // lo necesario para caber entero en la ventana.
        let (pos, _) = console_popup_geometry(1100.0, 700.0, 176.0, 300.0, screen);
        assert_eq!(pos.x, 1200.0 - CONSOLE_POPUP_SCREEN_MARGIN - 300.0);

        // Panel bajo (campo cerca del techo de la ventana): el clamp es
        // contra la VENTANA, no contra el panel — el borde inferior sigue
        // sobre el campo y el alto se recorta por arriba.
        let (pos, height) = console_popup_geometry(100.0, 150.0, 176.0, 300.0, screen);
        assert_eq!(pos.y, CONSOLE_POPUP_SCREEN_MARGIN);
        assert_eq!(pos.y + height, 150.0 - CONSOLE_POPUP_GAP);
        assert_eq!(
            height,
            150.0 - CONSOLE_POPUP_GAP - CONSOLE_POPUP_SCREEN_MARGIN
        );

        // Incluso con el campo pegado al borde superior de la ventana, el
        // popup nunca baja del input.
        let (pos, height) = console_popup_geometry(100.0, 20.0, 176.0, 300.0, screen);
        assert!(pos.y + height <= 20.0 - CONSOLE_POPUP_GAP + 0.001);
    }

    #[test]
    fn console_completion_state_resets_and_esc_suppresses() {
        use crate::editor::app::EditorApp;
        use crate::editor::cli::Cli;

        // Cli por defecto = proyecto 3D: ensure carga el catálogo 3D.
        let mut app = EditorApp::new(Cli::default());
        ensure_console_candidates(&mut app);
        assert!(app.rhai_console_candidates.len() > 50);
        assert!(
            app.rhai_console_candidates
                .iter()
                .any(|c| c.label == "engine.set_camera_filter")
        );

        app.rhai_console_input = "engine.".to_string();
        let sugg = console_suggestion(&app.rhai_console_input, 7, &app.rhai_console_candidates);
        refresh_completion_state(&mut app, &sugg);
        assert_eq!(app.rhai_console_completion_index, Some(0));
        assert!(!app.rhai_console_completion_active);

        // Esc: suprime para este token sin tocar el texto.
        app.rhai_console_completion_suppressed = Some(sugg.token.clone());
        assert!(completion_suppressed(&app, &sugg));
        assert_eq!(app.rhai_console_input, "engine.");

        // Al seguir tecleando (nuevo token) la supresión se levanta y la
        // selección vuelve al primer candidato de la nueva lista.
        app.rhai_console_completion_active = true;
        app.rhai_console_completion_index = Some(7);
        let sugg = console_suggestion("engine.dam", 10, &app.rhai_console_candidates);
        refresh_completion_state(&mut app, &sugg);
        assert!(!completion_suppressed(&app, &sugg));
        assert_eq!(app.rhai_console_completion_index, Some(0));
        assert!(!app.rhai_console_completion_active);
        assert_eq!(sugg.filtered.len(), 1);
    }
}
