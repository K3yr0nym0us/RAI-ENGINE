//! Barra superior del editor.
//!
//! Play/Debug controlan el motor directamente en Rust. No hay botón de Stop:
//! en modo juego se sale solo con F2 (ESC ya no sale del play).
//! Atajos F2 (play/parar), F3 (debug), F5 (autoguardado) y Ctrl+S (guardar):
//! ejecutan lo mismo que los botones; Ctrl+S guarda incluso tecleando en un
//! campo, el resto se ignora con el foco en un texto.
//! Guardar/Auto se ejecutan también en Rust: el editor mantiene el estado del
//! proyecto y escribe el `.raisave` (manifiesto + assets en contenedor RAIS).

use egui::{Align, Color32, Layout, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::{EditorApp, EditorStatus};
use crate::editor::i18n::Text;

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    handle_shortcuts(ui, app);
    let text = app.text();
    let compact = ui.available_width() < 600.0;

    ui.columns(3, |columns| {
        columns[0].with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add_space(8.0);
            left_group(ui, app, &text);
        });

        columns[1].with_layout(Layout::left_to_right(Align::Center), |ui| {
            // El `horizontal` limita la altura al de una fila; sin él el badge
            // se estiraría para ocupar toda la altura de la barra.
            ui.horizontal(|ui| center_group(ui, app, compact));
        });

        columns[2].with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            right_group(ui, app, compact, &text);
        });
    });
}

fn left_group(ui: &mut egui::Ui, app: &mut EditorApp, text: &Text) {
    let can_use = app.status == EditorStatus::Ready;
    let play_tip = format!("{} · F2", text.play_game);
    let debug_tip = format!("{} · F3", text.debug_hint);
    let play_label = format!("{} (F2)", text.play_game);
    let debug_label = format!("{} (F3)", text.debug);

    // En juego el cursor está capturado: este botón solo sirve para entrar,
    // para salir se usa F2 (ver handle_shortcuts).
    if labeled_button(
        ui,
        icons::PLAY,
        &play_label,
        Some(&play_tip),
        can_use && !app.preview_playing,
        app.preview_playing,
        crate::editor::theme::PLAY_BG,
    ) {
        set_preview_playing(app, true);
    }

    if labeled_button(
        ui,
        icons::BUG,
        &debug_label,
        Some(&debug_tip),
        can_use,
        app.debug_mode,
        crate::editor::theme::DEBUG_BG,
    ) {
        toggle_debug_mode(app);
    }
}

/// Atajos de la barra superior: F2 play/parar, F3 debug, Ctrl+S guardar,
/// F5 autoguardado. Ejecutan los mismos handlers que los botones.
///
/// Ctrl+S guarda también con el foco en un campo de texto (comportamiento
/// clásico), pero respeta la guarda de modal y la de repetición. El resto no
/// se dispara si un widget de texto tiene el foco
/// (`egui_wants_keyboard_input`, el mismo criterio que usa `host.rs` para no
/// robar el teclado al motor), si hay una modal abierta por encima
/// (`egui::Modal` no da foco, así que las F dispararían tras el backdrop), ni
/// con la repetición de tecla mantenida (solo el flanco de pulsación).
fn handle_shortcuts(ui: &egui::Ui, app: &mut EditorApp) {
    if ui.ctx().memory(|memory| memory.top_modal_layer().is_some()) {
        return;
    }
    // Ctrl+S antes de la guarda de texto: guardar mientras se teclea es lo
    // esperado; la modal de arriba sí lo bloquea. Mismo handler que el botón.
    if key_just_pressed(ui, egui::Key::S, true) && app.can_save() {
        app.begin_save(false);
    }
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let f2 = key_just_pressed(ui, egui::Key::F2, false);
    let f3 = key_just_pressed(ui, egui::Key::F3, false);
    let f5 = key_just_pressed(ui, egui::Key::F5, false);
    let can_use = app.status == EditorStatus::Ready;
    if f2 && can_use {
        set_preview_playing(app, !app.preview_playing);
    }
    if f3 && can_use {
        toggle_debug_mode(app);
    }
    if f5 && app.has_saved_once && !app.saving {
        app.toggle_auto_save();
    }
}

/// Pulsación de una tecla en este frame, sin repetición por mantenerla
/// pulsada (`key_pressed` incluye el repeat de egui y alternaría en bucle).
/// Solo lee los eventos del frame: no los consume, nadie más los pierde.
/// Con `with_ctrl` exige además Ctrl mantenido (Ctrl+S).
fn key_just_pressed(ui: &egui::Ui, key: egui::Key, with_ctrl: bool) -> bool {
    ui.ctx().input(|input| {
        input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: pressed_key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } if *pressed_key == key && (!with_ctrl || modifiers.ctrl)
            )
        })
    })
}

fn set_preview_playing(app: &mut EditorApp, playing: bool) {
    if playing {
        rai_engine_vulkan::gpu::reset_validation_stats();
        // Al entrar en play el motor resetea `active_tool` sin `ToolCancelled`:
        // el hint de colocación no debe sobrevivir ni dibujarse sobre el juego.
        app.placement_hint = None;
        app.send_engine(json!({ "cmd": "set_preview_playing", "playing": true }));
        app.preview_playing = true;
    } else {
        // Al parar NO se voltea `preview_playing` en local: lo hace
        // `events.rs` al recibir `preview_playing_changed`, donde se loguea
        // el resumen de validación (si se volteara aquí, perdería la
        // transición true→false y el resumen nunca se escribiría).
        app.send_engine(json!({ "cmd": "set_preview_playing", "playing": false }));
    }
}

fn toggle_debug_mode(app: &mut EditorApp) {
    app.debug_mode = !app.debug_mode;
    app.send_engine(json!({ "cmd": "set_debug_mode", "show": app.debug_mode }));
}

/// Negrita del tema: familia propia `rai-bold` (incluye Phosphor), igual que
/// `bottom_bar::bold_font`. `RichText::strong` no basta en este tema.
fn bold_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("rai-bold".into()))
}

fn center_group(ui: &mut egui::Ui, app: &EditorApp, compact: bool) {
    let project_type = app.cli.context.project_type.as_str();

    let title_font = egui::FontId::new(16.0, egui::FontFamily::Name("rai-bold".into()));

    // `ui.horizontal` ocuparía todo el ancho de la columna, así que medimos el
    // contenido y añadimos el espacio izquierdo necesario para centrarlo.
    let title_width = if compact {
        0.0
    } else {
        ui.ctx().fonts_mut(|fonts| {
            fonts
                .layout_no_wrap("RAI-ENGINE".to_owned(), title_font.clone(), Color32::WHITE)
                .rect
                .width()
        })
    };
    let badge_width = ui.ctx().fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(
                project_type.to_owned(),
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            )
            .rect
            .width()
    }) + 16.0; // márgenes del badge (7+7) + borde (1+1)
    let content_width = if compact {
        badge_width
    } else {
        title_width + ui.spacing().item_spacing.x + badge_width
    };
    ui.add_space(((ui.available_width() - content_width) * 0.5).max(0.0));

    if !compact {
        ui.label(
            RichText::new("RAI-ENGINE")
                .font(title_font)
                .color(crate::editor::theme::ACCENT),
        );
    }

    badge(
        ui,
        project_type,
        crate::editor::theme::BADGE_GREEN_BG,
        crate::editor::theme::BADGE_GREEN_TEXT,
        Some(crate::editor::theme::BADGE_GREEN_BORDER),
    );
}

fn right_group(ui: &mut egui::Ui, app: &mut EditorApp, compact: bool, text: &Text) {
    // El layout va de derecha a izquierda: primero Auto (extremo derecho),
    // luego Save y por último Build (a la izquierda del grupo).
    auto_button(ui, app, compact, text);
    save_button(ui, app, compact, text);
    build_button(ui, app, compact, text);
}

fn build_button(ui: &mut egui::Ui, app: &mut EditorApp, compact: bool, text: &Text) {
    let label = if compact {
        icons::PACKAGE.to_owned()
    } else {
        format!("{}  {}", icons::PACKAGE, text.build_game)
    };

    let button = egui::Button::new(
        RichText::new(label)
            .font(bold_font(14.0))
            .color(crate::editor::theme::TEXT),
    )
    .min_size(egui::vec2(0.0, 28.0))
    .fill(Color32::TRANSPARENT)
    .stroke(egui::Stroke::new(
        1.0,
        crate::editor::theme::PRIMARY_OUTLINE,
    ));

    let enabled = app.can_build();
    let response = ui.add_enabled(enabled, button);
    let response = if enabled {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(text.build_game)
    } else {
        let reason = if app.build_running {
            text.building_game
        } else if app.saving {
            text.saving_project
        } else {
            text.save_unavailable
        };
        response.on_disabled_hover_text(format!("{} — {reason}", text.build_game))
    };

    if enabled && response.clicked() {
        app.open_build_modal();
    }
}

/// Botón con icono y texto y fondo sólido. El fondo se oscurece al activarse y
/// un poco más mientras se mantiene pulsado; el borde es un tono claro del
/// propio color, no blanco.
fn labeled_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    tooltip: Option<&str>,
    enabled: bool,
    active: bool,
    fill: Color32,
) -> bool {
    // egui resuelve el estado visual con la respuesta del frame anterior;
    // leemos esa misma respuesta para reforzar el efecto al pulsar.
    let id = ui.next_auto_id();
    let pressed = ui
        .ctx()
        .read_response(id)
        .is_some_and(|response| response.is_pointer_button_down_on());

    let current_fill = if pressed {
        fill.lerp_to_gamma(Color32::BLACK, 0.40)
    } else if active {
        fill.lerp_to_gamma(Color32::BLACK, 0.22)
    } else {
        fill
    };
    let border = if active || pressed {
        fill.lerp_to_gamma(Color32::WHITE, 0.45)
    } else {
        fill
    };

    let text = RichText::new(format!("{}  {}", icon, label))
        .font(bold_font(14.0))
        .color(Color32::WHITE);
    let button = egui::Button::new(text)
        .min_size(egui::vec2(0.0, 30.0))
        .fill(current_fill)
        .stroke(egui::Stroke::new(1.0, border));

    let response = ui.add_enabled(enabled, button);
    // Deshabilitado (p. ej. Play en juego) el tooltip normal no se muestra:
    // se enseña como hover de deshabilitado para que el atajo sea descubrible.
    let response = if let Some(tooltip) = tooltip {
        if enabled {
            response.on_hover_text(tooltip)
        } else {
            response.on_disabled_hover_text(tooltip)
        }
    } else {
        response
    };
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    enabled && response.clicked()
}

fn save_button(ui: &mut egui::Ui, app: &mut EditorApp, compact: bool, text: &Text) {
    let label = if compact {
        icons::FLOPPY_DISK.to_owned()
    } else {
        format!("{}  {} (Ctrl+S)", icons::FLOPPY_DISK, text.save_project)
    };

    // Si el último guardado falló, el botón queda marcado en rojo.
    let failed = app.save_error.is_some();
    let color = if failed {
        crate::editor::theme::DANGER
    } else {
        crate::editor::theme::TEXT
    };
    let stroke = if failed {
        crate::editor::theme::DANGER
    } else {
        crate::editor::theme::PRIMARY_OUTLINE
    };

    let button = egui::Button::new(RichText::new(label).font(bold_font(14.0)).color(color))
        .min_size(egui::vec2(0.0, 28.0))
        .fill(Color32::TRANSPARENT)
        .stroke(egui::Stroke::new(1.0, stroke));

    let enabled = app.can_save();
    let response = ui.add_enabled(enabled, button);
    let response = if enabled {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{} · Ctrl+S", text.save))
    } else {
        let reason = if app.saving {
            text.saving_project
        } else {
            text.save_unavailable
        };
        response.on_disabled_hover_text(format!("{} — {reason}", text.save))
    };

    if enabled && response.clicked() {
        app.begin_save(false);
    }
}

fn auto_button(ui: &mut egui::Ui, app: &mut EditorApp, compact: bool, text: &Text) {
    let label = if compact {
        icons::CLOCK.to_owned()
    } else {
        format!(
            "{}  {} (F5)",
            icons::CLOCK,
            if app.auto_save_enabled {
                text.auto_on
            } else {
                text.auto_off
            }
        )
    };

    let color = if app.auto_save_enabled {
        crate::editor::theme::WARNING_TEXT
    } else {
        crate::editor::theme::OUTLINE_SECONDARY
    };
    let fill = if app.auto_save_enabled {
        crate::editor::theme::WARNING
    } else {
        Color32::TRANSPARENT
    };

    let button = egui::Button::new(RichText::new(label).font(bold_font(14.0)).color(color))
        .min_size(egui::vec2(0.0, 28.0))
        .fill(fill)
        .stroke(egui::Stroke::new(
            1.0,
            crate::editor::theme::OUTLINE_SECONDARY,
        ));

    let enabled = app.has_saved_once && !app.saving;
    let response = ui.add_enabled(enabled, button);
    let response = if enabled {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{} · F5",
                if app.auto_save_enabled {
                    text.auto_on
                } else {
                    text.auto_off
                }
            ))
    } else {
        let reason = if !app.has_saved_once {
            text.save_first
        } else {
            text.saving_project
        };
        response.on_disabled_hover_text(reason)
    };

    if enabled && response.clicked() {
        app.toggle_auto_save();
    }
}

fn badge(
    ui: &mut egui::Ui,
    label: &str,
    fill: Color32,
    text_color: Color32,
    border: Option<Color32>,
) {
    let mut frame = egui::Frame::new()
        .fill(fill)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(7, 1));

    if let Some(border) = border {
        frame = frame.stroke(egui::Stroke::new(1.0, border));
    }

    frame.show(ui, |ui| {
        ui.label(RichText::new(label).size(12.0).color(text_color));
    });
}
