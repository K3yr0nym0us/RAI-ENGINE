use egui::{Color32, RichText};

use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::worldgen;

use super::super::widgets;

pub(super) const DANGER_BG: Color32 = Color32::from_rgb(0x84, 0x1c, 0x24);
pub(super) const DANGER_TEXT: Color32 = Color32::from_rgb(0xff, 0xd8, 0xda);
/// `h-100`: los dos fieldsets de la fila comparten la altura del más alto.
pub(super) const FIELDSET_PAIR_MIN_HEIGHT: f32 = 244.0;
/// Los dos paneles de la fila (terreno / blueprints) comparten altura.
pub(super) const SIDE_PANEL_MIN_HEIGHT: f32 = 520.0;

// Colores Bootstrap del `WorldGenModalBody` original (root font 14 px).
const BTN_PRIMARY: Color32 = Color32::from_rgb(0x0d, 0x6e, 0xfd);
const BTN_PRIMARY_HOVER: Color32 = Color32::from_rgb(0x0b, 0x5e, 0xd7);
const BTN_SECONDARY: Color32 = Color32::from_rgb(0x6c, 0x75, 0x7d);
const BTN_DANGER: Color32 = Color32::from_rgb(0xdc, 0x35, 0x45);

#[derive(Clone, Copy)]
pub(super) enum Btn {
    /// `.btn-primary` - Generar mundo.
    Primary,
    /// `.btn-outline-secondary` - Detener.
    OutlineSecondary,
    /// `.btn-outline-danger` - Limpiar.
    OutlineDanger,
}

/// Spinner circular tipo Bootstrap (`spinner-border-sm`), animado con el
/// tiempo de la app. Se usa en lugar del icono de play mientras se genera.
fn draw_spinner(ui: &egui::Ui, center: egui::Pos2, radius: f32, color: Color32) {
    // Sin repeticiones el spinner se quedaría quieto: pedimos repintado.
    ui.ctx().request_repaint();
    let time = ui.ctx().input(|input| input.time) as f32;
    let angle = time * 5.0;
    let painter = ui.painter();
    painter.circle(
        center,
        radius,
        Color32::TRANSPARENT,
        egui::Stroke::new(2.0, color.linear_multiply(0.3)),
    );
    let sweep = std::f32::consts::FRAC_PI_2 * 1.4;
    let steps = 14;
    let points: Vec<egui::Pos2> = (0..=steps)
        .map(|index| {
            let a = angle + sweep * (index as f32 / steps as f32);
            center + egui::vec2(a.cos() * radius, a.sin() * radius)
        })
        .collect();
    painter.line(points, egui::Stroke::new(2.0, color));
}

/// Botones del modal original. Se pintan aquí para no cambiar el estilo
/// `Primary` verde que `widgets::modal_button` usa en las demás modales egui.
pub(super) fn bootstrap_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    kind: Btn,
    width: f32,
    enabled: bool,
    spinner: bool,
) -> bool {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.5 };

    let (fill, hover_fill, stroke, text) = match kind {
        Btn::Primary => (BTN_PRIMARY, BTN_PRIMARY_HOVER, BTN_PRIMARY, Color32::WHITE),
        Btn::OutlineSecondary => (
            Color32::TRANSPARENT,
            BTN_SECONDARY,
            BTN_SECONDARY,
            BTN_SECONDARY,
        ),
        Btn::OutlineDanger => (Color32::TRANSPARENT, BTN_DANGER, BTN_DANGER, BTN_DANGER),
    };
    // Bootstrap: los outline se rellenan y pasan a texto blanco en hover.
    let (fill, text) = if hovered {
        (hover_fill, Color32::WHITE)
    } else {
        (fill, text)
    };

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(4),
        fill.linear_multiply(alpha),
        egui::Stroke::new(1.0, stroke.linear_multiply(alpha)),
        egui::StrokeKind::Inside,
    );
    let font = egui::FontId::proportional(13.0);
    let text_color = text.linear_multiply(alpha);
    if spinner {
        // Igual que el React: `spinner-border spinner-border-sm me-1` antes
        // del texto mientras se escanean columnas / se generan chunks.
        let radius = 6.5;
        let gap = 6.0;
        let text_width = painter
            .layout_no_wrap(label.to_owned(), font.clone(), text_color)
            .size()
            .x;
        let start_x = rect.center().x - (radius * 2.0 + gap + text_width) * 0.5;
        draw_spinner(
            ui,
            egui::pos2(start_x + radius, rect.center().y),
            radius,
            text_color,
        );
        painter.text(
            egui::pos2(
                start_x + radius * 2.0 + gap + text_width * 0.5,
                rect.center().y,
            ),
            egui::Align2::CENTER_CENTER,
            label,
            font,
            text_color,
        );
    } else {
        let content = if icon.is_empty() {
            label.to_owned()
        } else {
            format!("{icon}  {label}")
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            content,
            font,
            text_color,
        );
    }

    enabled && response.clicked()
}

/// Barra de progreso con porcentaje y contador para las dos fases de la
/// generación: escaneo de columnas y creación de chunks. El motor emite
/// `world_gen_progress` en ambas, así que siempre hay algo que mostrar.
pub(super) fn generation_progress(
    ui: &mut egui::Ui,
    locale: crate::editor::cli::Locale,
    generation: worldgen::Generation,
) {
    let (label, done, total) = match generation.phase {
        worldgen::GenerationPhase::Scan => (
            t(locale, "Scanning columns."),
            generation.completed,
            generation.total,
        ),
        worldgen::GenerationPhase::Mesh => (
            t(locale, "Generating world."),
            generation.completed,
            generation.total,
        ),
    };
    let ratio = if total > 0 {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let detail = if total > 0 {
        format!(
            "{label} — {done}/{total} ({}%)",
            (ratio * 100.0).round() as u32
        )
    } else {
        label
    };
    ui.label(RichText::new(detail).size(11.0).color(theme::TEXT_MUTED));
    ui.add_space(3.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(4), theme::BORDER);
    if ratio > 0.0 {
        let mut filled = rect;
        filled.max.x = rect.min.x + rect.width() * ratio;
        painter.rect_filled(filled, egui::CornerRadius::same(4), theme::CONTROL_BLUE);
    }
}

pub(super) fn t(locale: crate::editor::cli::Locale, en: &'static str) -> String {
    tr(locale, en).to_string()
}

pub(super) fn localize_toast(locale: crate::editor::cli::Locale, message: &str) -> String {
    match message {
        "World ready" => t(locale, "World ready"),
        "World generation failed" => t(locale, "World generation failed"),
        "Worldgen plugin not installed" => t(locale, "Worldgen plugin not installed"),
        "Importing world models before placing them." => {
            t(locale, "Importing world models before placing them.")
        }
        other => match other.strip_prefix("Model import failed: ") {
            Some(names) => format!("{} {names}", t(locale, "Model import failed:")),
            None => other.to_string(),
        },
    }
}

/// Marco con borde y leyenda equivalente a `<fieldset><legend>`.
pub(super) fn fieldset(
    ui: &mut egui::Ui,
    legend: &str,
    centered: bool,
    min_height: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(6)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            // React: `<fieldset class="col-6 h-100">` es block-level: ocupa
            // todo el ancho que le toca. egui encoge el Frame a su contenido
            // salvo que se fuerce el ancho del ui interior.
            ui.set_width(ui.available_width());
            if min_height > 0.0 {
                ui.set_min_height(min_height);
            }
            // React: `<legend class="fs-5 fw-semibold text-uppercase">`; con
            // root de 14 px, `fs-5` son 17.5 px. Centrado con el ancho real
            // del texto en vez del offset fijo que usaba la migra inicial.
            let title = legend.to_uppercase();
            if centered {
                // `add_space` en un layout top_down suma espacio VERTICAL:
                // tiene que ir dentro de una fila horizontal para centrar.
                widgets::top_row(ui, |ui| {
                    let width = ui
                        .painter()
                        .layout_no_wrap(
                            title.clone(),
                            egui::FontId::proportional(17.5),
                            theme::TEXT,
                        )
                        .size()
                        .x;
                    let space = ((ui.available_width() - width) * 0.5).max(0.0);
                    ui.add_space(space);
                    ui.label(
                        RichText::new(title.clone())
                            .size(17.5)
                            .strong()
                            .color(theme::TEXT),
                    );
                });
            } else {
                ui.label(RichText::new(title).size(17.5).strong().color(theme::TEXT));
            }
            ui.add_space(2.0);
            add_contents(ui);
        });
}

/// Altura fija para todos los labels: así un texto de dos líneas no desplaza
/// su input respecto a los de la misma fila.
pub(super) const FIELD_LABEL_HEIGHT: f32 = 30.0;

/// Slider of a count with its icon and name. `value` is what was asked for;
/// the knob and the figure show what the map size allows.
pub(super) fn count_slider(
    ui: &mut egui::Ui,
    locale: crate::editor::cli::Locale,
    icon: &str,
    label: &str,
    value: &mut u32,
    cap: u32,
) {
    ui.vertical(|ui| {
        ui.add_space(6.0);
        let width = ui.available_width();
        // Not `add_sized`: its justified layout letter-spaces wrapped text.
        ui.allocate_ui_with_layout(
            egui::vec2(width, FIELD_LABEL_HEIGHT),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_size(egui::vec2(width, FIELD_LABEL_HEIGHT));
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{icon}  {label}"))
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    )
                    .wrap(),
                );
            },
        );
        limited_slider(ui, locale, value, cap);
    });
}

/// Slider from zero to `cap` with its figure underneath. A larger request is
/// kept, shown in brackets, until the slider is moved.
pub(super) fn limited_slider(
    ui: &mut egui::Ui,
    locale: crate::editor::cli::Locale,
    value: &mut u32,
    cap: u32,
) -> bool {
    let shown = (*value).min(cap);
    let mut next = shown as f32;
    let changed =
        widgets::range_slider_no_tooltip(ui, &mut next, 0.0, cap as f32, 1.0, theme::CONTROL_BLUE)
            && next.round() as u32 != shown;
    if changed {
        *value = next.round() as u32;
    }
    let requested = *value;
    let figure = if requested > cap {
        format!("{cap} / {cap} ({requested})")
    } else {
        format!("{requested} / {cap}")
    };
    let response = ui.label(RichText::new(figure).size(11.0).color(theme::TEXT_MUTED));
    if requested > cap {
        response.on_hover_text(
            t(locale, "Requested {n}; this map size allows up to {max}")
                .replace("{n}", &requested.to_string())
                .replace("{max}", &cap.to_string()),
        );
    }
    changed
}

pub(super) fn slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    suffix: &str,
) {
    ui.add_space(10.0);
    ui.label(
        RichText::new(format!("{label}: {value:.2}{suffix}"))
            .size(12.0)
            .color(theme::TEXT_MUTED),
    );
    // Mismo range que el resto del editor; ocupa todo el ancho disponible.
    widgets::range_slider(ui, value, min, max, step, theme::CONTROL_BLUE);
}
