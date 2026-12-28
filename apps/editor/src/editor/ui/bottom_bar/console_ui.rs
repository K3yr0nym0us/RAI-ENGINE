use egui::RichText;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::ui::components as ui_kit;

use super::console::{
    ConsoleArrowAction, ConsoleSuggestion, accept_console_candidate, completion_move,
    completion_suppressed, console_arrow_action, console_cursor_byte, console_suggestion,
    ensure_console_candidates, enter_accepts_completion, refresh_completion_state,
};
use super::{CONSOLE_FIELD_HEIGHT, CONSOLE_ROW_MARGIN_Y, console_row_active, rhai_console_ready};

/// Ancho del botón Enviar de la consola Rhai.
const CONSOLE_SEND_WIDTH: f32 = 100.0;

/// Alto máximo de la lista de autocompletado de la consola Rhai.
const CONSOLE_POPUP_MAX_HEIGHT: f32 = 176.0;

/// Ancho máximo de la lista de autocompletado de la consola Rhai.
const CONSOLE_POPUP_MAX_WIDTH: f32 = 460.0;

/// Alto estimado de cada fila de la lista de autocompletado.
const CONSOLE_POPUP_ITEM_HEIGHT: f32 = 22.0;

/// Opacidad del ghost text del autocompletado.
const CONSOLE_GHOST_ALPHA: f32 = 0.5;

/// Hueco entre el borde inferior del popup y el borde superior del campo.
pub(super) const CONSOLE_POPUP_GAP: f32 = 6.0;

/// Margen mínimo del popup contra los bordes de la ventana del editor.
pub(super) const CONSOLE_POPUP_SCREEN_MARGIN: f32 = 4.0;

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
///   historial de la sesión.
///
/// El gating lo aplica el llamante con el mismo `add_enabled_ui` que la
/// franja de filtros (`rhai_console_ready`): sin `Ready`, fila inerte y
/// atenuada. Aquí `ready` además corta la intercepción de teclas y el
/// pintado de ghost/lista (el ámbito deshabilitado no basta: `consume_key`
/// seguiría consumiendo con un foco anterior registrado). Al volver a
/// `Ready`, borrador e historial están intactos (deshabilitar no limpia).
pub(super) fn console_input_row(ui: &mut egui::Ui, app: &mut EditorApp) {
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
                        ConsoleArrowAction::HistoryUp => super::console::rhai_history_prev(app),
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
                        ConsoleArrowAction::HistoryDown => super::console::rhai_history_next(app),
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
                let hint = format!("{} — engine.damage_life(25)", tr(locale, "Rhai console"));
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
                    super::console::submit_rhai_console(app);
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
pub(super) fn console_text_origin(field_rect: egui::Rect, line_height: f32) -> egui::Pos2 {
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
pub(super) fn tab_locks_focus(ghost_visible: bool, popup_open: bool) -> bool {
    ghost_visible || popup_open
}

/// Filtro de foco del campo: el del propio `TextEdit` (flechas capturadas,
/// Esc libre) más el bloqueo de Tab decidido arriba. Con `tab: true`,
/// `Focus::begin_pass` no anota dirección al pulsar Tab y el campo no se
/// rinde al dibujarse — `consume_key` por sí solo llega tarde para el foco.
pub(super) fn console_focus_filter(tab_locked: bool) -> egui::EventFilter {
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

/// Texto visible de una fila del completador: solo el miembro
/// (`damage_life`), sin el namespace. El label interno y la inserción al
/// aceptar siguen siendo la cadena completa (`engine.damage_life`).
pub(super) fn completion_display_label(label: &str) -> &str {
    label.strip_prefix("engine.").unwrap_or(label)
}

/// Geometría del popup (pura): nace en la X del `.` hacia la derecha y el
/// borde inferior queda SIEMPRE sobre el campo (`field_top - gap`), creciendo
/// hacia arriba; si el alto deseado no cabe hasta el borde de la ventana, se
/// recorta por arriba. Devuelve posición y alto efectivo. Único clamp
/// horizontal: que quepa entero en la ventana, desplazando a la izquierda
/// solo lo necesario (nunca más allá del margen izquierdo).
pub(super) fn console_popup_geometry(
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
                                let label = if !candidate.detail.is_empty() {
                                    format!("{display}  {}", candidate.detail)
                                } else if candidate.is_function {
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
