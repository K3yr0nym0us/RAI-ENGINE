//! Consola inferior del editor.
//!
//! Fondo `#03050d`, borde superior `#202545`, monospace pequeño, verde para
//! eventos y rojo para errores, con auto-scroll. Arriba lleva una franja de capas
//! para ajustar la verbosidad en caliente.

use egui::{Rect, RichText};

use crate::editor::app::{EditorApp, EditorStatus};
use crate::editor::i18n::tr;

mod console;
mod console_ui;
mod layer_strip;
#[cfg(test)]
mod tests;

/// Bootstrap `small` sobre base 14 px (0.875em).
pub(super) const LOG_FONT_SIZE: f32 = 12.5;

/// Alto del campo de la consola: el mismo que el botón Enviar del catálogo
/// (`modal_button` mide 30 en `widgets/modal_button.rs`). El campo nunca supera este
/// alto: `text_field_margin_y` garantiza fila+márgenes ≤ pedido.
pub(super) const CONSOLE_FIELD_HEIGHT: f32 = 30.0;

/// Márgenes verticales del `Frame` de la fila de la consola (arriba y abajo).
pub(super) const CONSOLE_ROW_MARGIN_Y: i8 = 7;

/// Alto TOTAL de la fila de la consola Rhai inferior, descompuesto: márgenes
/// del `Frame` (7+7) + fila (el mayor entre campo y botón, ambos 30). La
/// vista de logs descuenta exactamente esto, para que el contenido llene
/// el panel sin exceso: un solo px de más se realimenta frame a frame
/// porque `Panel::bottom` persiste el rect del contenido como nuevo tamaño.
pub(super) const CONSOLE_INPUT_ROW_HEIGHT: f32 =
    2.0 * (CONSOLE_ROW_MARGIN_Y as f32) + CONSOLE_FIELD_HEIGHT;

/// Alto del scroll de logs para un alto disponible dado dentro del `Frame`
/// de logs: todo el disponible menos la fila de la consola, para que
/// franja + frame de logs (incl. su margen inferior) + fila == panel.
pub(super) fn console_scroll_max_height(available_inside_logs_frame: f32) -> f32 {
    (available_inside_logs_frame - CONSOLE_INPUT_ROW_HEIGHT).max(24.0)
}

/// ¿Está listo el motor para operar la fila de la consola? La misma
/// condición que la franja de filtros de logs: solo `Ready` habilita campo,
/// botón y autocompletado. Deshabilitar nunca limpia borrador ni historial.
pub(super) fn rhai_console_ready(status: EditorStatus) -> bool {
    status == EditorStatus::Ready
}

/// La fila solo procesa teclado y sugerencias con motor listo y foco: sin
/// `Ready` no hay consumo de teclas del campo ni ghost/lista, aunque
/// quedara un foco anterior registrado.
pub(super) fn console_row_active(ready: bool, focused: bool) -> bool {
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
    {
        crate::editor_profile_scope!("ui/console_filters");
        ui.add_enabled_ui(enabled, |ui| layer_strip::log_layer_strip(ui, app));
    }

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
    // Se cachea en `EditorApp` y solo se reconstruye cuando cambia la vista.
    let log_len = app.log.len();

    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            // Sin margen superior: los logs empiezan justo bajo la línea divisoria.
            top: 0,
            bottom: 7,
        })
        .show(ui, |ui| {
            show_logs(ui, app, log_len, text.empty_log);
        });

    // Consola Rhai: input fijo en la parte inferior del cuadro de logs. El
    // mismo gating que la franja de filtros: hasta `Ready`, campo, ghost,
    // lista y botón quedan inertes (el borrador no se limpia).
    {
        crate::editor_profile_scope!("ui/console_input");
        ui.add_enabled_ui(enabled, |ui| console_ui::console_input_row(ui, app));
    }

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
            // Exactamente la cadena pintada arriba, no otra lectura.
            let full = app.log_text_cached().to_owned();
            ui.ctx().copy_text(full);
        }
    }
}

/// Cached layout of the console text for the current content, width and scale.
#[derive(Clone)]
struct LogGalley {
    generation: u64,
    wrap_width: u32,
    pixels_per_point: u32,
    atlas: std::sync::Arc<egui::Galley>,
    galley: std::sync::Arc<egui::Galley>,
}

/// Identity of the current font atlas. egui returns the same `Arc` for a text
/// laid out on every pass, until it rebuilds the atlas (new font definitions,
/// atlas overflow, text options), which also drops its galley cache. Glyphs of
/// a galley laid out against an older atlas would be drawn garbled.
fn font_atlas_sentinel(ui: &egui::Ui) -> std::sync::Arc<egui::Galley> {
    ui.fonts_mut(|fonts| {
        fonts.layout_no_wrap(
            ".".to_owned(),
            egui::FontId::monospace(LOG_FONT_SIZE),
            egui::Color32::WHITE,
        )
    })
}

/// Read-only log view backed by the cached console text.
fn show_logs(ui: &mut egui::Ui, app: &mut EditorApp, log_len: usize, empty_log: &str) {
    crate::editor_profile_scope!("ui/console_logs");
    // Sin separación extra entre líneas.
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
            if log_len == 0 {
                ui.label(
                    RichText::new(empty_log)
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
            let (full, generation) = app.log_console_text();
            let mut view: &str = full;
            let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                let cache_id = egui::Id::new("editor_log_text_galley");
                let wrap_bits = wrap_width.to_bits();
                let ppp_bits = ui.ctx().pixels_per_point().to_bits();
                let atlas = font_atlas_sentinel(ui);
                let cached = ui.ctx().data_mut(|data| {
                    let slot = data.get_temp_mut_or_insert_with(cache_id, || None::<LogGalley>);
                    slot.as_ref()
                        .filter(|cache| {
                            cache.generation == generation
                                && cache.wrap_width == wrap_bits
                                && cache.pixels_per_point == ppp_bits
                                && std::sync::Arc::ptr_eq(&cache.atlas, &atlas)
                        })
                        .map(|cache| cache.galley.clone())
                });
                if let Some(galley) = cached {
                    return galley;
                }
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
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                ui.ctx().data_mut(|data| {
                    let slot = data.get_temp_mut_or_insert_with(cache_id, || None::<LogGalley>);
                    *slot = Some(LogGalley {
                        generation,
                        wrap_width: wrap_bits,
                        pixels_per_point: ppp_bits,
                        atlas: atlas.clone(),
                        galley: galley.clone(),
                    });
                });
                galley
            };
            let output = egui::TextEdit::multiline(&mut view)
                .id_salt("editor_log_text")
                .font(egui::TextStyle::Monospace)
                .text_color(crate::editor::theme::SUCCESS)
                .frame(egui::Frame::NONE)
                .background_color(egui::Color32::TRANSPARENT)
                .desired_width(ui.available_width())
                .desired_rows(log_len.min(200))
                .min_size(egui::vec2(ui.available_width(), fill_height))
                .layouter(&mut layouter)
                .show(ui);
            // Focused without a selection, Ctrl+C copies the whole log; with
            // one, the `TextEdit` copies it. Unfocused, the key is the engine's.
            let has_selection = output.cursor_range.is_some_and(|range| !range.is_empty());
            if output.response.has_focus()
                && !has_selection
                && ui.input(|input| input.events.contains(&egui::Event::Copy))
            {
                ui.ctx().copy_text(full.to_owned());
            }
        });
}

/// Texto de la consola visible (una línea por entrada, errores prefijados).
/// Es la única fuente tanto del `TextEdit` como de la copia del botón:
/// `app.log` ya lleva los filtros de capas y nivel aplicados.
#[cfg(test)]
pub(super) fn console_text(app: &EditorApp) -> String {
    crate::editor::app::format_log_entries(&app.log)
}
