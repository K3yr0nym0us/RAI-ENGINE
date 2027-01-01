//! Marco dividido del editor (Fase 1).
//!
//! Estructura:
//! - Sidebars de 268 px a toda la altura.
//! - Columna central con barra superior, viewport del motor y consola.
//!
//! En esta fase solo se dibujan las cajas y sus etiquetas: los componentes
//! reales llegan en las fases 2–4.

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::screen_preview;
use egui_phosphor::regular as icons;

use super::{bottom_bar, sidebar_left, sidebar_right, top_bar, widgets};

/// Side of the uploaded logo, enough for the loading indicator on HiDPI.
const LOADING_LOGO_PIXELS: u32 = 256;

/// App icon as a texture. The bytes are embedded and checked by a test, so a
/// decode failure only leaves a blank square.
fn loading_logo(ctx: &egui::Context) -> egui::TextureHandle {
    let image = rai_engine_core::assets::image_decode::decode_image_bytes(
        rai_engine_core::platform::APP_ICON_PNG,
    )
    .map(|image| {
        let resized = image
            .thumbnail(LOADING_LOGO_PIXELS, LOADING_LOGO_PIXELS)
            .to_rgba8();
        let size = [resized.width() as usize, resized.height() as usize];
        egui::ColorImage::from_rgba_unmultiplied(size, resized.as_raw())
    })
    .unwrap_or_else(|| egui::ColorImage::filled([1, 1], egui::Color32::TRANSPARENT));
    ctx.load_texture("loading-logo", image, egui::TextureOptions::LINEAR)
}

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    let text = app.text();
    let full_height = ui.max_rect().height();
    let default_console_height = console_height(full_height);

    // Las sidebars ocupan toda la altura.
    egui::Panel::left("editor_sidebar_left")
        .exact_size(crate::editor::theme::SIDEBAR_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(panel_frame(crate::editor::theme::PANEL_BG))
        .show(ui, |ui| {
            let _stage = crate::editor::host::frame_timing::span(
                crate::editor::host::frame_timing::Stage::UiSidebarLeft,
            );
            crate::editor_profile_scope!("ui/sidebar_left");
            sidebar_left::show(ui, app);
            sidebar_divider(ui, true);
        });

    egui::Panel::right("editor_sidebar_right")
        .exact_size(crate::editor::theme::SIDEBAR_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(panel_frame(crate::editor::theme::PANEL_BG))
        .show(ui, |ui| {
            let _stage = crate::editor::host::frame_timing::span(
                crate::editor::host::frame_timing::Stage::UiSidebarRight,
            );
            crate::editor_profile_scope!("ui/sidebar_right");
            sidebar_right::show(ui, app);
            sidebar_divider(ui, false);
        });

    // Barra superior y consola solo en la columna central.
    egui::Panel::top("editor_top_bar")
        .exact_size(crate::editor::theme::TOP_BAR_HEIGHT)
        .show_separator_line(false)
        .frame(panel_frame(crate::editor::theme::PANEL_BG))
        .show(ui, |ui| {
            let _stage = crate::editor::host::frame_timing::span(
                crate::editor::host::frame_timing::Stage::UiTopBar,
            );
            crate::editor_profile_scope!("ui/top_bar");
            top_bar::show(ui, app);
        });

    // Panel redimensionable: el borde superior es un divisor que se arrastra con
    // el ratón. egui guarda la altura elegida en su memoria (clave `editor_log_console`)
    // y el `CentralPanel` de abajo ocupa el espacio restante, así que el rect del
    // viewport y el render del motor se ajustan solos en cada frame.
    egui::Panel::bottom("editor_log_console")
        .default_size(default_console_height)
        .size_range(MIN_CONSOLE_HEIGHT..=max_console_height(full_height))
        .resizable(true)
        .show_separator_line(false)
        .frame(panel_frame(crate::editor::theme::LOG_BG))
        .show(ui, |ui| {
            let _stage = crate::editor::host::frame_timing::span(
                crate::editor::host::frame_timing::Stage::UiConsole,
            );
            crate::editor_profile_scope!("ui/console");
            bottom_bar::show(ui, app);
        });

    if app.timeline.open && app.cli.context.is_3d() {
        egui::Panel::bottom("piece_timeline_panel")
            .default_size(220.0)
            .size_range(140.0..=420.0)
            .resizable(true)
            .show_separator_line(true)
            .frame(panel_frame(crate::editor::theme::PANEL_BG))
            .show(ui, |ui| {
                super::piece_timeline_panel::show(ui, app);
            });
    }

    // El centro queda limpio: aquí se dibuja la escena del motor en el mismo swapchain.
    // Mientras arranca, solo se muestra un texto en esta área; el resto de la UI ya está vivo.
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let _stage = crate::editor::host::frame_timing::span(
                crate::editor::host::frame_timing::Stage::UiViewport,
            );
            crate::editor_profile_scope!("ui/viewport");
            let central = ui.max_rect();
            let screen = app.screen_preview.fit(central, ui.ctx().pixels_per_point());
            app.viewport_rect = Some(screen);
            app.central_rect = Some(central);
            screen_preview::paint_bars(ui.painter(), central, screen);
            if !app.engine_loading {
                app.loading_logo = None;
            }
            if app.engine_loading {
                // Centrado solo en el área del viewport.
                let source = if app.cli.context.is_3d() {
                    "Starting 3D engine..."
                } else {
                    "Starting 2D engine..."
                };
                let logo = app
                    .loading_logo
                    .get_or_insert_with(|| loading_logo(ui.ctx()))
                    .id();
                widgets::loading_indicator(ui, central, Some(logo), tr(app.cli.locale, source));
            } else if let Some(error) = app.engine_error.as_deref() {
                ui.painter().text(
                    central.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{}: {error}", text.engine_error),
                    egui::FontId::proportional(16.0),
                    crate::editor::theme::DANGER,
                );
            } else if !app.preview_playing
                && bottom_hint_kind(app.placement_hint.is_some(), hud_edit_controls_visible(app))
                    == BottomHintKind::HudEdit
            {
                // Edición HUD activa (grilla visible: su espejo en el editor
                // es `hud_edit_controls_visible`): los controles son los del
                // HUD, no los de navegación del mundo. Sin pulso: es ayuda
                // permanente mientras dura la edición, como la navegación.
                widgets::viewport_notification(
                    ui,
                    egui::Align2::CENTER_CENTER,
                    viewport_bottom_hint_pos(central),
                    central.width() - 16.0,
                    hud_edit_hint(app.cli.locale),
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::TEXT,
                );
            } else if !app.preview_playing
                && let Some(hint) = app.placement_hint.as_deref()
            {
                // Único sitio de hints del viewport: abajo-centro, con el
                // mismo estilo que la píldora de navegación (abajo). Mientras
                // una herramienta de colocación/emisor está activa se muestra
                // SOLO este aviso, pulsando suave, y la ayuda de navegación se
                // oculta (ver el guard de abajo) hasta colocar y soltar el ghost.
                let alpha = placement_hint_alpha(ui.ctx().input(|input| input.time));
                ui.ctx().request_repaint();
                widgets::viewport_notification_with_alpha(
                    ui,
                    egui::Align2::CENTER_CENTER,
                    viewport_bottom_hint_pos(central),
                    central.width() - 16.0,
                    hint,
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::TEXT,
                    alpha,
                );
            }

            // Aviso textual de snap durante el arrastre del gizmo 2D.
            let snap_pill_drawn = !app.engine_loading
                && app.engine_error.is_none()
                && !app.preview_playing
                && app.snap_hint_visible;
            if snap_pill_drawn {
                widgets::viewport_notification(
                    ui,
                    egui::Align2::LEFT_TOP,
                    central.min + egui::vec2(12.0, 12.0),
                    central.width().min(420.0),
                    snap_hint_text(app.cli.locale),
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::INFO,
                );
            }

            if let Some((loaded, total)) = app.scene_stream.filter(|_| !app.engine_loading) {
                widgets::viewport_notification(
                    ui,
                    egui::Align2::CENTER_CENTER,
                    egui::pos2(central.center().x, central.min.y + 24.0),
                    central.width() - 16.0,
                    &format!(
                        "{} {loaded}/{total}",
                        tr(app.cli.locale, "Loading distant models")
                    ),
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::TEXT,
                );
            }

            // Píldora de coordenadas de la cámara activa, arriba a la izquierda:
            // siempre en edición y en play solo con el modo debug (botón
            // Debug/F3). El texto es solo lectura y pasivo
            // (`viewport_notification` pinta con el painter y no captura clicks
            // del viewport); únicamente el segmento-boton adyacente, con el
            // mismo estilo de píldora, es interactivo. Si la píldora de snap
            // se pinta este frame, la de cámara va debajo (el botón no cambia
            // el alto de la fila: el apilado sigue usando VIEWPORT_PILL_HEIGHT).
            if !app.engine_loading
                && app.engine_error.is_none()
                && camera_pill_visible(
                    app.preview_playing,
                    app.debug_mode,
                    hud_edit_controls_visible(app),
                )
                && let Some(position) = app.camera_position
            {
                let is_3d = app.cli.context.is_3d();
                let pos = camera_pill_pos(central, snap_pill_drawn);
                let font = egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into()));
                let text = camera_pill_text(position, is_3d);
                // Presupuesto total (texto + segmento del botón), como el snap.
                let max_width = (central.width().min(420.0)
                    - (VIEWPORT_PILL_HEIGHT + COPY_BUTTON_GAP))
                    .max(1.0);
                widgets::viewport_notification(
                    ui,
                    egui::Align2::LEFT_TOP,
                    pos,
                    max_width,
                    &text,
                    font.clone(),
                    crate::editor::theme::TEXT,
                );
                // Ancho que aplicó el widget a la píldora de texto (sin spans
                // de tecla en este texto: ancho del glyph + 28 de padding).
                let pill_width = (ui
                    .painter()
                    .layout_no_wrap(text, font, crate::editor::theme::TEXT)
                    .size()
                    .x
                    + 28.0)
                    .min(max_width)
                    .max(1.0);
                let segment = camera_copy_button_rect(pos, pill_width);
                if segment.right() <= central.max.x {
                    ui.painter().rect_filled(
                        segment,
                        egui::CornerRadius::same(6),
                        egui::Color32::from_black_alpha(150),
                    );
                    let icon_rect = egui::Rect::from_center_size(
                        segment.center(),
                        egui::vec2(COPY_BUTTON_ICON_SIZE, COPY_BUTTON_ICON_SIZE),
                    );
                    let copied = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(icon_rect), |ui| {
                            widgets::icon_action(
                                ui,
                                icons::COPY,
                                COPY_BUTTON_ICON_SIZE,
                                crate::editor::theme::TEXT,
                                crate::editor::i18n::tr(app.cli.locale, "Copy coordinates"),
                            )
                        })
                        .inner;
                    if copied {
                        ui.ctx().copy_text(camera_coords_copy_text(position, is_3d));
                    }
                }
            }

            // Ayuda permanente de navegación en modo edición (no en play, donde
            // los controles los define el script). Se pinta abajo-centro, el
            // mismo sitio que el hint de colocación: nunca los dos a la vez,
            // porque con la colocación activa manda su píldora (ver arriba).
            if !app.engine_loading
                && app.engine_error.is_none()
                && !app.preview_playing
                && bottom_hint_kind(app.placement_hint.is_some(), hud_edit_controls_visible(app))
                    == BottomHintKind::Navigation
            {
                let nav_hint = navigation_hint(app.cli.context.is_3d(), app.cli.locale);
                widgets::viewport_notification(
                    ui,
                    egui::Align2::CENTER_CENTER,
                    viewport_bottom_hint_pos(central),
                    central.width() - 16.0,
                    nav_hint,
                    // Familia bold registrada en `theme::install_fonts`.
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::TEXT,
                );
            }

            // Result of the last .glb export (the water notice uses the same toast).
            let mut export_toast_expired = false;
            if app.water_notice.is_none()
                && let Some(notice) = app.glb_export_notice.as_mut()
            {
                export_toast_expired =
                    !widgets::floating_toast(ui, notice.kind, &notice.text, &mut notice.start_time);
            }
            if export_toast_expired {
                app.glb_export_notice = None;
            }

            // Métricas en la esquina superior derecha del viewport, como un HUD
            // de juego. El check de la consola controla su visibilidad.
            if app.show_metrics && !app.engine_loading && app.engine_error.is_none() {
                super::metrics_overlay::show(ui, central, app.metrics, app.cli.locale);
            }
        });
}

fn panel_frame(fill: egui::Color32) -> egui::Frame {
    egui::Frame::new().fill(fill)
}

/// Línea de 1 px entre una sidebar y el área central del motor.
/// Se dibuja dentro del rect del panel para que no quede fuera del clip.
fn sidebar_divider(ui: &mut egui::Ui, left: bool) {
    let rect = ui.max_rect();
    let x = if left {
        rect.right() - 1.0
    } else {
        rect.left()
    };
    ui.painter().line_segment(
        [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
        egui::Stroke::new(1.0, crate::editor::theme::SIDEBAR_DIVIDER),
    );
}

/// Altura inicial de la consola: 30 % del alto disponible, con un mínimo de 120 px.
const MIN_CONSOLE_HEIGHT: f32 = 120.0;
/// Hueco mínimo que se reserva para el viewport del motor al arrastrar el divisor.
const MIN_VIEWPORT_HEIGHT: f32 = 160.0;

fn console_height(full_height: f32) -> f32 {
    (full_height * 0.30).max(MIN_CONSOLE_HEIGHT)
}

/// Tope de la consola para que el viewport nunca quede demasiado pequeño.
fn max_console_height(full_height: f32) -> f32 {
    (full_height - crate::editor::theme::TOP_BAR_HEIGHT - MIN_VIEWPORT_HEIGHT)
        .max(MIN_CONSOLE_HEIGHT)
}

/// Posición inferior-centro compartida por TODOS los hints del viewport
/// (colocación/emisor y navegación): un solo sitio, nunca dos píldoras.
fn viewport_bottom_hint_pos(rect: egui::Rect) -> egui::Pos2 {
    egui::pos2(
        rect.center().x,
        (rect.max.y - 20.0).min(rect.center().y + rect.height() * 0.38),
    )
}

/// Periodo del pulso del hint de colocación, en segundos.
const PLACEMENT_HINT_PULSE_PERIOD: f64 = 2.0;

/// Pulso sinusoidal suave del hint de colocación: alfa en 0.55..=1.0 con
/// periodo [`PLACEMENT_HINT_PULSE_PERIOD`] sobre el reloj de egui (`input.time`),
/// para atraer la mirada sin parpadeo brusco. En t=0 vale el punto medio.
fn placement_hint_alpha(time: f64) -> f32 {
    let wave = (std::f64::consts::TAU * time / PLACEMENT_HINT_PULSE_PERIOD).sin() as f32;
    0.55 + 0.45 * (0.5 + 0.5 * wave)
}

fn navigation_hint(is_3d: bool, locale: Locale) -> &'static str {
    if is_3d {
        crate::editor::i18n::tr(
            locale,
            "Click the engine window · [WASD] move · [Space] up · [C] down · Right mouse look",
        )
    } else {
        crate::editor::i18n::tr(locale, "Right click to drag · Mouse wheel Zoom")
    }
}

fn snap_hint_text(locale: Locale) -> &'static str {
    crate::editor::i18n::tr(locale, "Hold [Shift] to snap to grid")
}

/// `true` cuando el motor está en edición HUD y su grilla NDC es visible.
///
/// Lee el espejo del modo real (`hud_editor::hud_edit_active`), no las
/// ventanas abiertas: cerrar la grande o la mini solo oculta
/// (`hud_editor::close_window`/`close_for_placement`), y la píldora debe
/// seguir en modo HUD hasta ESC (`end_edit`) o un reset global. El guard
/// `!preview_playing` vive en el llamante, como en el resto de hints.
fn hud_edit_controls_visible(app: &EditorApp) -> bool {
    crate::editor::hud_editor::hud_edit_active(app)
}

/// Cuál de las tres píldoras inferiores manda (pura, testeable sin `Ui`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BottomHintKind {
    Placement,
    HudEdit,
    Navigation,
}

fn bottom_hint_kind(placement_active: bool, hud_edit_active: bool) -> BottomHintKind {
    if placement_active {
        BottomHintKind::Placement
    } else if hud_edit_active {
        BottomHintKind::HudEdit
    } else {
        BottomHintKind::Navigation
    }
}

/// Margen de la esquina superior izquierda del viewport (el mismo de las
/// píldoras de snap y de métricas).
const VIEWPORT_TOP_LEFT_MARGIN: f32 = 12.0;
/// Alto fijo de la píldora `viewport_notification` (ver `crates/ui/src/widgets/notification.rs`).
const VIEWPORT_PILL_HEIGHT: f32 = 34.0;
/// Hueco entre la píldora de texto y su segmento-boton adyacente.
const COPY_BUTTON_GAP: f32 = 6.0;
/// Lado del glyph del botón copiar; cabe en el alto de la píldora (34).
const COPY_BUTTON_ICON_SIZE: f32 = 22.0;

/// Visibilidad pura de la píldora «CAM …»: siempre en edición; en play solo
/// con el modo debug activo (botón Debug/F3, `app.debug_mode`). Nunca durante
/// la edición HUD: estorba al colocar elementos.
fn camera_pill_visible(preview_playing: bool, debug_mode: bool, hud_edit_active: bool) -> bool {
    !hud_edit_active && (!preview_playing || debug_mode)
}

/// Coordenadas tal cual se copian al portapapeles, sin prefijo:
/// `X(<num>), Y(<num>), Z(<num>)` en 3D y `X(<num>), Y(<num>)` en 2D, con 2
/// decimales; el signo del número va dentro del paréntesis (`Z(-8.91)`) y el
/// `-0.0` se normaliza a `0.00`.
fn camera_coords_copy_text(position: [f32; 3], is_3d: bool) -> String {
    let coord = |value: f32| if value == 0.0 { 0.0 } else { value };
    if is_3d {
        format!(
            "X({:.2}), Y({:.2}), Z({:.2})",
            coord(position[0]),
            coord(position[1]),
            coord(position[2])
        )
    } else {
        format!("X({:.2}), Y({:.2})", coord(position[0]), coord(position[1]))
    }
}

/// Texto de la píldora: prefijo `COORDS` + las coordenadas de copiar.
fn camera_pill_text(position: [f32; 3], is_3d: bool) -> String {
    format!("COORDS {}", camera_coords_copy_text(position, is_3d))
}

/// Ancla superior izquierda de la píldora de cámara: con el margen habitual, o
/// debajo de la píldora de snap (alto fijo + hueco de 8) si se pinta este frame.
fn camera_pill_pos(rect: egui::Rect, below_snap_hint: bool) -> egui::Pos2 {
    let y = if below_snap_hint {
        VIEWPORT_TOP_LEFT_MARGIN + VIEWPORT_PILL_HEIGHT + 8.0
    } else {
        VIEWPORT_TOP_LEFT_MARGIN
    };
    rect.min + egui::vec2(VIEWPORT_TOP_LEFT_MARGIN, y)
}

/// Rect del segmento-boton copiar adyacente a la píldora de texto: cuadrado
/// del mismo alto que la píldora, a `COPY_BUTTON_GAP` de su borde derecho (el
/// alto total no cambia, así el apilado sobre la píldora de snap se mantiene).
fn camera_copy_button_rect(pill_pos: egui::Pos2, pill_width: f32) -> egui::Rect {
    egui::Rect::from_min_size(
        egui::pos2(pill_pos.x + pill_width + COPY_BUTTON_GAP, pill_pos.y),
        egui::vec2(VIEWPORT_PILL_HEIGHT, VIEWPORT_PILL_HEIGHT),
    )
}

/// Controles de edición HUD universales y reales (verificados en el código
/// del motor), acotados a lo cierto para cualquier elemento: arrastrar
/// mueve los que se pueden arrastrar, [Shift]+arrastrar ajusta a la
/// cuadrícula, [Ctrl]+clic marca/desmarca varios elementos (arrastrar uno
/// marcado mueve el grupo), clic derecho abre la mini-modal y [Esc] sale
/// de la edición. Sin promo de resize/doble-clic: el resize por esquinas
/// solo existe hoy para texto/botón/imagen y el doble clic solo edita
/// cajas de texto, así que no caben en un hint genérico sin mentir.
fn hud_edit_hint(locale: Locale) -> &'static str {
    crate::editor::i18n::tr(
        locale,
        "Drag to move · [Shift] + drag snaps to grid · [Ctrl] + click marks multiple · Right click: properties · [Esc] exits HUD editing",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_logo_decodes_for_the_loading_indicator() {
        let side = LOADING_LOGO_PIXELS as usize;
        assert_eq!(loading_logo(&egui::Context::default()).size(), [side, side]);
    }

    #[test]
    fn the_loading_text_fits_the_smallest_viewport_in_every_locale() {
        use crate::editor::theme::{MIN_WINDOW_WIDTH, SIDEBAR_WIDTH};

        let width = MIN_WINDOW_WIDTH - 2.0 * SIDEBAR_WIDTH;
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 300.0));
        for code in ["en", "es", "de", "pt-BR", "ja", "zh-Hans"] {
            let locale = Locale::parse(code);
            let ctx = egui::Context::default();
            crate::editor::theme::apply(&ctx);
            crate::editor::theme::set_font_language(&ctx, locale);
            for source in ["Starting 2D engine...", "Starting 3D engine..."] {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    widgets::loading_indicator(ui, area, None, tr(locale, source));
                });
                output.textures_delta.clear();
                for clipped in &output.shapes {
                    if let egui::Shape::Text(letter) = &clipped.shape {
                        let rect = letter.galley.rect.translate(letter.pos.to_vec2());
                        assert!(
                            rect.left() >= area.left() && rect.right() <= area.right(),
                            "{code}: {source} does not fit in {width} points"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn console_is_thirty_percent_of_the_height() {
        assert!((console_height(800.0) - 240.0).abs() < 0.01);
        assert!((console_height(1080.0) - 324.0).abs() < 0.01);
    }

    #[test]
    fn console_never_goes_below_the_minimum() {
        assert_eq!(console_height(300.0), 120.0);
        assert_eq!(console_height(0.0), 120.0);
    }

    #[test]
    fn console_cannot_eat_the_whole_viewport() {
        assert_eq!(max_console_height(800.0), 800.0 - 46.0 - 160.0);
        assert_eq!(max_console_height(200.0), MIN_CONSOLE_HEIGHT);
    }

    #[test]
    fn default_console_height_is_within_the_drag_range() {
        for height in [0.0, 200.0, 600.0, 1080.0, 2000.0] {
            assert!(console_height(height) >= MIN_CONSOLE_HEIGHT);
            assert!(console_height(height) <= max_console_height(height));
        }
    }

    #[test]
    fn snap_hint_is_text_in_both_locales() {
        assert_eq!(
            snap_hint_text(Locale::parse("es")),
            "Mantén [Shift] para autoajustar a la cuadrícula",
        );
        assert_eq!(
            snap_hint_text(Locale::parse("en")),
            "Hold [Shift] to snap to grid"
        );
    }

    #[test]
    fn navigation_hint_matches_the_open_engine() {
        assert_eq!(
            navigation_hint(false, Locale::parse("es")),
            "Clic derecho para arrastrar · Rueda del mouse Zoom",
        );
        assert_eq!(
            navigation_hint(false, Locale::parse("en")),
            "Right click to drag · Mouse wheel Zoom",
        );
        assert!(navigation_hint(true, Locale::parse("es")).contains("[WASD]"));
        assert!(navigation_hint(true, Locale::parse("en")).contains("Right mouse look"));
    }

    #[test]
    fn bottom_hint_priority_is_placement_then_hud_edit_then_navigation() {
        assert_eq!(bottom_hint_kind(true, true), BottomHintKind::Placement);
        assert_eq!(bottom_hint_kind(true, false), BottomHintKind::Placement);
        assert_eq!(bottom_hint_kind(false, true), BottomHintKind::HudEdit);
        assert_eq!(bottom_hint_kind(false, false), BottomHintKind::Navigation);
        // El texto HUD menciona los gestos reales (snap con Shift y
        // multiselección con Ctrl+clic), incluye la salida por ESC y cabe
        // en la píldora (≈130 caracteres en inglés).
        assert!(hud_edit_hint(Locale::parse("en")).contains("[Shift]"));
        assert!(hud_edit_hint(Locale::parse("en")).contains("[Ctrl] + click"));
        assert!(hud_edit_hint(Locale::parse("es")).contains("[Shift]"));
        assert!(hud_edit_hint(Locale::parse("es")).contains("[Ctrl] + clic"));
        assert!(hud_edit_hint(Locale::parse("en")).contains("Right click"));
        assert!(hud_edit_hint(Locale::parse("en")).contains("[Esc]"));
        assert!(hud_edit_hint(Locale::parse("en")).chars().count() <= 130);
        assert!(hud_edit_hint(Locale::parse("es")).contains("[Esc]"));
    }

    #[test]
    fn placement_hint_alpha_pulses_smoothly_between_limits() {
        // En t=0 el seno vale 0: punto medio del rango.
        assert!((placement_hint_alpha(0.0) - 0.775).abs() < 0.001);
        // Cuarto y tres cuartos de periodo: extremos del pulso.
        assert!((placement_hint_alpha(PLACEMENT_HINT_PULSE_PERIOD / 4.0) - 1.0).abs() < 0.001);
        assert!((placement_hint_alpha(PLACEMENT_HINT_PULSE_PERIOD * 0.75) - 0.55).abs() < 0.001);
        // Nunca sale de 0.55..=1.0 en dos periodos completos.
        for step in 0..200 {
            let alpha = placement_hint_alpha(step as f64 * 0.02);
            assert!((0.55..=1.0).contains(&alpha), "alpha={alpha}");
        }
    }

    #[test]
    fn bottom_hint_pos_is_centered_low_in_the_viewport() {
        let tall = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(800.0, 800.0));
        let pos = viewport_bottom_hint_pos(tall);
        assert_eq!(pos.x, 400.0);
        assert!((pos.y - (400.0 + 800.0 * 0.38)).abs() < 0.01);

        // Viewport bajo: se respeta el margen inferior de 20 px.
        let short = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(800.0, 100.0));
        assert_eq!(viewport_bottom_hint_pos(short).y, 80.0);
    }

    #[test]
    fn camera_pill_visible_in_edit_and_only_with_debug_in_play() {
        // Edición: siempre visible, con o sin debug.
        assert!(camera_pill_visible(false, false, false));
        assert!(camera_pill_visible(false, true, false));
        // Play: oculta salvo con el modo debug (botón Debug/F3) activo.
        assert!(!camera_pill_visible(true, false, false));
        assert!(camera_pill_visible(true, true, false));
    }

    #[test]
    fn camera_pill_hidden_while_editing_the_hud() {
        for preview_playing in [false, true] {
            for debug_mode in [false, true] {
                assert!(!camera_pill_visible(preview_playing, debug_mode, true));
            }
        }
    }

    #[test]
    fn camera_pill_text_formats_3d_and_2d_with_two_decimals() {
        assert_eq!(
            camera_pill_text([12.34, 5.6, -8.91], true),
            "COORDS X(12.34), Y(5.60), Z(-8.91)"
        );
        assert_eq!(
            camera_pill_text([12.34, 5.6, -8.91], false),
            "COORDS X(12.34), Y(5.60)"
        );
        assert_eq!(
            camera_pill_text([-1.5, -2.25, -3.0], true),
            "COORDS X(-1.50), Y(-2.25), Z(-3.00)"
        );
        assert_eq!(
            camera_pill_text([-1.5, -2.25, -3.0], false),
            "COORDS X(-1.50), Y(-2.25)"
        );
        // El cero negativo no se muestra como «-0.00».
        assert_eq!(
            camera_pill_text([-0.0, 0.0, 0.0], true),
            "COORDS X(0.00), Y(0.00), Z(0.00)"
        );
    }

    #[test]
    fn camera_coords_copy_text_omits_the_coords_prefix() {
        assert_eq!(
            camera_coords_copy_text([12.34, 5.6, -8.91], true),
            "X(12.34), Y(5.60), Z(-8.91)"
        );
        assert_eq!(
            camera_coords_copy_text([12.34, 5.6, -8.91], false),
            "X(12.34), Y(5.60)"
        );
        assert_eq!(
            camera_coords_copy_text([-1.5, -2.25, -3.0], true),
            "X(-1.50), Y(-2.25), Z(-3.00)"
        );
        assert_eq!(
            camera_coords_copy_text([-0.0, 0.0, 0.0], false),
            "X(0.00), Y(0.00)"
        );
        // La píldora es exactamente el prefijo + el texto que se copia.
        assert_eq!(
            camera_pill_text([1.0, 2.0, 3.0], true),
            format!("COORDS {}", camera_coords_copy_text([1.0, 2.0, 3.0], true))
        );
    }

    #[test]
    fn camera_copy_button_sits_beside_the_pill_at_pill_height() {
        let segment = camera_copy_button_rect(egui::pos2(112.0, 62.0), 200.0);
        // Adyacente: hueco de 6 tras el borde derecho de la píldora de texto.
        assert_eq!(segment.min, egui::pos2(112.0 + 200.0 + 6.0, 62.0));
        // Mismo alto que la píldora: el apilado sobre el snap no se desajusta.
        assert_eq!(segment.height(), VIEWPORT_PILL_HEIGHT);
        // El glyph cabe dentro del segmento en ambas dimensiones.
        let icon_rect = egui::Rect::from_center_size(
            segment.center(),
            egui::vec2(COPY_BUTTON_ICON_SIZE, COPY_BUTTON_ICON_SIZE),
        );
        assert!(segment.contains_rect(icon_rect));
    }

    #[test]
    fn camera_pill_stacks_below_the_snap_hint() {
        let rect = egui::Rect::from_min_max(egui::pos2(100.0, 50.0), egui::pos2(900.0, 650.0));
        // Sin snap: esquina superior izquierda con el margen de 12 px.
        assert_eq!(camera_pill_pos(rect, false), egui::pos2(112.0, 62.0));
        // Con snap: debajo de su píldora (alto 34 + hueco 8 sobre el margen).
        assert_eq!(
            camera_pill_pos(rect, true),
            egui::pos2(112.0, 50.0 + 12.0 + 34.0 + 8.0)
        );
        assert!(camera_pill_pos(rect, true).y > camera_pill_pos(rect, false).y);
    }
}
