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

use super::{bottom_bar, sidebar_left, sidebar_right, top_bar, widgets};

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    let text = app.text();
    let full_height = ui.max_rect().height();
    let default_console_height = console_height(full_height);

    // Las sidebars ocupan toda la altura, como en React.
    egui::Panel::left("editor_sidebar_left")
        .exact_size(crate::editor::theme::SIDEBAR_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(panel_frame(crate::editor::theme::PANEL_BG))
        .show(ui, |ui| {
            sidebar_left::show(ui, app);
            sidebar_divider(ui, true);
        });

    egui::Panel::right("editor_sidebar_right")
        .exact_size(crate::editor::theme::SIDEBAR_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(panel_frame(crate::editor::theme::PANEL_BG))
        .show(ui, |ui| {
            sidebar_right::show(ui, app);
            sidebar_divider(ui, false);
        });

    // Barra superior y consola solo en la columna central.
    egui::Panel::top("editor_top_bar")
        .exact_size(crate::editor::theme::TOP_BAR_HEIGHT)
        .show_separator_line(false)
        .frame(panel_frame(crate::editor::theme::PANEL_BG))
        .show(ui, |ui| {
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
            bottom_bar::show(ui, app);
        });

    // El centro queda limpio: aquí se dibuja la escena del motor en el mismo swapchain.
    // Mientras arranca, solo se muestra un texto en esta área; el resto de la UI ya está vivo.
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            app.viewport_rect = Some(rect);
            if app.engine_loading {
                // Spinner + texto centrados solo en el área del viewport.
                let center = rect.center();
                let spinner = egui::Rect::from_center_size(
                    center - egui::vec2(0.0, 22.0),
                    egui::vec2(28.0, 28.0),
                );
                ui.put(spinner, egui::Spinner::new().size(26.0));
                ui.painter().text(
                    center + egui::vec2(0.0, 16.0),
                    egui::Align2::CENTER_CENTER,
                    text.loading_engine,
                    egui::FontId::proportional(16.0),
                    crate::editor::theme::TEXT_MUTED,
                );
            } else if let Some(error) = app.engine_error.as_deref() {
                ui.painter().text(
                    rect.center(),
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
                    viewport_bottom_hint_pos(rect),
                    rect.width() - 16.0,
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
                    viewport_bottom_hint_pos(rect),
                    rect.width() - 16.0,
                    hint,
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::TEXT,
                    alpha,
                );
            }

            // Aviso textual de snap durante el arrastre del gizmo 2D.
            if !app.engine_loading
                && app.engine_error.is_none()
                && !app.preview_playing
                && app.snap_hint_visible
            {
                widgets::viewport_notification(
                    ui,
                    egui::Align2::LEFT_TOP,
                    rect.min + egui::vec2(12.0, 12.0),
                    rect.width().min(420.0),
                    snap_hint_text(app.cli.locale),
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::INFO,
                );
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
                    viewport_bottom_hint_pos(rect),
                    rect.width() - 16.0,
                    nav_hint,
                    // Familia bold registrada en `theme::install_fonts`.
                    egui::FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
                    crate::editor::theme::TEXT,
                );
            }

            // Métricas en la esquina superior derecha del viewport, como un HUD
            // de juego. El check de la consola controla su visibilidad.
            if app.show_metrics && !app.engine_loading && app.engine_error.is_none() {
                super::metrics_overlay::show(ui, rect, app.metrics, app.cli.locale);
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
    crate::editor::i18n::tr(locale, "Hold [Ctrl] to snap to grid")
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
            "Mantén [Ctrl] para autoajustar a la cuadrícula",
        );
        assert_eq!(
            snap_hint_text(Locale::parse("en")),
            "Hold [Ctrl] to snap to grid"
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
}
