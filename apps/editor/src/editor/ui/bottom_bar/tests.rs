use super::console::{
    ConsoleArrowAction, ConsoleCandidate, apply_console_completion, completion_move,
    completion_suppressed, console_arrow_action, console_cursor_in_string, console_suggestion,
    console_token_at, ensure_console_candidates, enter_accepts_completion,
    refresh_completion_state, rhai_history_next, rhai_history_prev, submit_rhai_console,
};
use super::console_ui::{
    CONSOLE_POPUP_GAP, CONSOLE_POPUP_SCREEN_MARGIN, completion_display_label, console_focus_filter,
    console_input_row, console_popup_geometry, console_text_origin, tab_locks_focus,
};
use super::layer_strip::{layer_visible, log_layer_strip};
use super::{
    CONSOLE_FIELD_HEIGHT, CONSOLE_INPUT_ROW_HEIGHT, CONSOLE_ROW_MARGIN_Y, console_row_active,
    console_scroll_max_height, console_text, rhai_console_ready, show,
};
use rai_engine_core::logging::{LogLayer, LogVerbosity};

#[test]
fn each_engine_shows_only_its_scene_layer() {
    assert!(layer_visible(true, LogLayer::World3d));
    assert!(!layer_visible(true, LogLayer::World2d));
    assert!(layer_visible(false, LogLayer::World2d));
    assert!(!layer_visible(false, LogLayer::World3d));
    assert!(layer_visible(true, LogLayer::Engine));
    assert!(layer_visible(false, LogLayer::Editor));
    // Sin check: las teclas y «Debug» dependen del nivel; los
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
        "el log debe conservar la l├¡nea completa"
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
    // en el `TextEdit` y la que copia el bot├│n: deben coincidir.
    app.log_layers.set(LogLayer::Editor, true);
    app.log_layers.set(LogLayer::Physics, false);
    app.log_verbosity = LogVerbosity::Info;
    app.rebuild_log_view();
    assert_eq!(console_text(&app), "uno\n[ERROR] fallo\n");

    // Debug suma las l├¡neas Debug de las capas visibles.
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
    // Pasar la ├║ltima restaura el borrador guardado.
    rhai_history_next(&mut app);
    assert_eq!(app.rhai_console_input, "borrador");
    assert_eq!(app.rhai_console_history_index, None);
}

#[test]
fn rhai_console_submit_sends_snippet_and_echoes_line() {
    use crate::editor::app::{EditorApp, EditorStatus};
    use crate::editor::cli::Cli;

    let mut app = EditorApp::new(Cli::default());
    app.rhai_console_input = "engine.damage_life(25)".to_string();
    // Sin motor listo no se env├¡a ni se registra, y el borrador queda
    // intacto (deshabilitada Ôëá limpiada): al llegar a Ready se env├¡a tal cual.
    submit_rhai_console(&mut app);
    assert!(app.pending_engine.borrow().is_empty());
    assert!(app.log_history.is_empty());
    assert_eq!(
        app.rhai_console_input, "engine.damage_life(25)",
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
        Some("engine.damage_life(25)")
    );
    drop(pending);
    assert!(
        app.log_history
            .iter()
            .any(|entry| entry.text == "[Consola] > engine.damage_life(25)"),
        "la l├¡nea enviada debe quedar en la consola"
    );

    // La respuesta del motor se pinta como l├¡nea siguiente.
    app.log_engine_event(&serde_json::json!({
        "event": "rhai_snippet_result",
        "value": "75",
    }));
    assert!(
        app.log_history
            .iter()
            .any(|entry| entry.text == "[Consola] => 75"),
        "el valor devuelto debe pintar su l├¡nea"
    );
    app.log_engine_event(&serde_json::json!({
        "event": "rhai_snippet_result",
        "error": "Error compilando en consola Rhai: boom",
    }));
    assert!(
        app.log_history.iter().any(|entry| entry.is_error
            && entry.text == "[Consola] Error compilando en consola Rhai: boom"),
        "el error debe pintar l├¡nea de error"
    );
}

#[test]
fn rhai_console_row_blocked_until_ready() {
    use crate::editor::app::{EditorApp, EditorStatus};
    use crate::editor::cli::Cli;

    // Misma condici├│n que la franja de filtros: solo Ready habilita.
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

/// Regresi├│n del panel que crec├¡a solo: el contenido debe llenar el
/// panel EXACTAMENTE (franja + logs + fila == alto del panel), porque
/// `Panel::bottom` persiste el rect del contenido como tama├▒o para el
/// frame siguiente ÔÇö cualquier exceso se suma frame a frame. R├®plica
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
                app.push_log(format!("[Motor] l├¡nea {i}"), false);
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
    // Descomposici├│n fijada: m├írgenes de la fila (7+7) + campo/bot├│n (30).
    assert_eq!(CONSOLE_INPUT_ROW_HEIGHT, 44.0);
    assert_eq!(
        CONSOLE_INPUT_ROW_HEIGHT,
        2.0 * f32::from(CONSOLE_ROW_MARGIN_Y) + CONSOLE_FIELD_HEIGHT
    );
    // Del m├¡nimo del panel (120: 120 ÔêÆ franja 32 ÔêÆ margen inferior 7 = 81)
    // a un panel grande: scroll + fila == disponible, sin deriva.
    for available in [81.0, 201.0, 668.0] {
        assert_eq!(
            console_scroll_max_height(available) + CONSOLE_INPUT_ROW_HEIGHT,
            available,
            "available={available}"
        );
    }
}

/// Medici├│n por piezas en un interior de 240px: la fila real ocupa
/// exactamente la deducci├│n y el total llena el interior sin exceso.
#[test]
fn console_row_fills_panel_exactly() {
    use crate::editor::app::{EditorApp, EditorStatus};
    use crate::editor::cli::Cli;

    let ctx = egui::Context::default();
    rai_engine_ui::theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    app.status = EditorStatus::Ready;
    app.push_log("[Motor] l├¡nea".to_string(), false);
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

fn candidate_by_label<'a>(catalog: &'a [ConsoleCandidate], label: &str) -> &'a ConsoleCandidate {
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
    // texto tras ├®l queda fuera (sin ghost, ver abajo).
    let (start, token) = console_token_at("engine.damage", 10);
    assert_eq!((start, token.as_str()), (0, "engine.dam"));
    // Con prefijo previo: el token empieza tras el espacio.
    assert_eq!(
        console_token_at("x = engine.dam", 14),
        (4, "engine.dam".to_string())
    );
    // Tras `(` el token queda vac├¡o (funci├│n reci├®n aceptada).
    assert_eq!(console_token_at("engine.life(", 12), (12, String::new()));
    assert!(!console_cursor_in_string("engine.log(\"en", 11));
    assert!(console_cursor_in_string("engine.log(\"en", 14));
    assert!(!console_cursor_in_string("\"a\" + engine.dam", 16));
}

#[test]
fn console_ghost_and_popup_from_real_catalog() {
    let catalog = catalog3d();
    // `en` ÔåÆ ghost ┬½gine┬╗ del namespace, sin lista.
    let sugg = console_suggestion("en", 2, &catalog);
    assert_eq!(sugg.ghost.as_deref(), Some("gine"));
    assert_eq!(
        sugg.ghost_candidate.map(|i| catalog[i].label.as_str()),
        Some("engine")
    );
    assert!(!sugg.popup_open);

    // `engine.dam` ÔåÆ ghost de damage_life con `(` y lista filtrada a ├®l.
    let sugg = console_suggestion("engine.dam", 10, &catalog);
    assert_eq!(sugg.ghost.as_deref(), Some("age_life("));
    assert!(sugg.popup_open);
    assert_eq!(sugg.filtered.len(), 1);
    assert_eq!(catalog[sugg.filtered[0]].label, "engine.damage_life");

    // Nombre completo de funci├│n: el ghost es solo el `(`.
    let sugg = console_suggestion("engine.damage_life", 18, &catalog);
    assert_eq!(sugg.ghost.as_deref(), Some("("));

    // `engine.` ÔåÆ sin ghost ├║nico, pero lista completa del perfil (>50).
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
    // Ghost `en` ÔåÆ `engine` (namespace sin par├®ntesis), cursor al final.
    let engine = candidate_by_label(&catalog, "engine");
    let (text, cursor) = apply_console_completion("en", 0, 2, engine);
    assert_eq!((text.as_str(), cursor), ("engine", 6));

    // Desde la lista: reemplaza solo el token hasta el cursor y deja el
    // resto de la l├¡nea intacto.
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
    // Ôåæ/Ôåô: lista si est├í abierta, historial si no (con wrap en la lista).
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

    // Enter: acepta solo con lista abierta y selecci├│n activa; si no,
    // env├¡a (el env├¡o real vive en `submit_rhai_console`, ya testeado).
    assert!(enter_accepts_completion(true, true));
    assert!(!enter_accepts_completion(true, false));
    assert!(!enter_accepts_completion(false, true));
    assert!(!enter_accepts_completion(false, false));
}

#[test]
fn console_tab_lock_keeps_focus_only_when_accepting() {
    // Tab solo se bloquea cuando aceptar├¡a algo (ghost o lista); sin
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
    // left+8 / top+margen redondeado (6) ÔÇö misma fn que usa el widget
    // del cat├ílogo, as├¡ la fila del ghost y la del texto coinciden.
    let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(300.0, 30.0));
    let origin = console_text_origin(rect, 17.2);
    assert_eq!(origin, egui::pos2(108.0, 56.0));
    // A 26px el margen es el hist├│rico (4).
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 26.0));
    assert_eq!(console_text_origin(rect, 17.2), egui::pos2(8.0, 4.0));
}

#[test]
fn completion_display_label_hides_namespace_prefix() {
    // La fila muestra solo el miembro; la inserci├│n sigue completa.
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
    // contra la VENTANA, no contra el panel ÔÇö el borde inferior sigue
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

    // Cli por defecto = proyecto 3D: ensure carga el cat├ílogo 3D.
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

    // Al seguir tecleando (nuevo token) la supresi├│n se levanta y la
    // selecci├│n vuelve al primer candidato de la nueva lista.
    app.rhai_console_completion_active = true;
    app.rhai_console_completion_index = Some(7);
    let sugg = console_suggestion("engine.dam", 10, &app.rhai_console_candidates);
    refresh_completion_state(&mut app, &sugg);
    assert!(!completion_suppressed(&app, &sugg));
    assert_eq!(app.rhai_console_completion_index, Some(0));
    assert!(!app.rhai_console_completion_active);
    assert_eq!(sugg.filtered.len(), 1);
}

#[test]
fn font_atlas_sentinel_changes_only_when_the_fonts_are_rebuilt() {
    let ctx = egui::Context::default();
    let sentinel = || {
        let mut galley = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            galley = Some(super::font_atlas_sentinel(ui));
        });
        output.textures_delta.clear();
        galley.expect("pass ran")
    };

    let first = sentinel();
    assert!(std::sync::Arc::ptr_eq(&first, &sentinel()));

    let mut fonts = egui::FontDefinitions::default();
    let family = fonts
        .families
        .get_mut(&egui::FontFamily::Monospace)
        .expect("monospace family");
    family.reverse();
    ctx.set_fonts(fonts);
    assert!(!std::sync::Arc::ptr_eq(&first, &sentinel()));
}
