//! Implementación de los controles visuales del editor.
//!
//! **No copies estos estilos a mano ni uses `egui::Button` / `Slider` / `Checkbox`.**
//! El índice de qué función usar está en `crate::components`.
//! Los botones anchos se pintan a mano para centrar icono + texto, como Bootstrap
//! `.btn` (egui alinea a la izquierda cuando el botón se estira).

use egui::{Align, Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind};
use egui_phosphor::regular as icons;

use crate::number_draft::{
    NumberDraft, format_number, format_stepped_value, parse_number_text, stepped_from_text,
};

pub fn caption(ui: &mut egui::Ui, label: &str) {
    ui.label(
        RichText::new(label)
            .size(12.0)
            .strong()
            .color(crate::theme::TEXT_MUTED),
    );
}

pub fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(12.0)
            .italics()
            .color(crate::theme::TEXT_MUTED),
    );
}

/// Nota pequeña del sidebar derecho (React: 0.72rem).
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(10.0)
            .color(crate::theme::TEXT_MUTED),
    );
}

/// Fila de carga: spinner pequeño + texto tenue. Para acciones en curso que
/// bloquean temporalmente un control.
pub fn inline_loader(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0));
        ui.label(
            RichText::new(text)
                .size(10.0)
                .color(crate::theme::TEXT_MUTED),
        );
    });
}

/// Nota aún más pequeña (React: 0.68rem).
pub fn tiny(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(9.5)
            .color(crate::theme::TEXT_MUTED),
    );
}

/// Fila `label ... valor` con el valor a la derecha en color info.
pub fn label_value(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(12.0)
                .color(crate::theme::TEXT_MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).size(12.0).color(crate::theme::INFO));
        });
    });
}

/// Etiquetas extremas de un range (p. ej. Nítido / Suave).
pub fn range_end_labels(ui: &mut egui::Ui, left: &str, right: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(left)
                .size(9.5)
                .color(crate::theme::TEXT_MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(right)
                    .size(9.5)
                    .color(crate::theme::TEXT_MUTED),
            );
        });
    });
}

/// Range de Bootstrap interactivo. Devuelve `true` si el valor cambió.
pub fn range_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    accent: Color32,
) -> bool {
    range_slider_impl(ui, value, min, max, step, accent, true)
}

/// Igual que `range_slider` pero sin el tooltip de valor al pasar el cursor.
pub fn range_slider_no_tooltip(
    ui: &mut egui::Ui,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    accent: Color32,
) -> bool {
    range_slider_impl(ui, value, min, max, step, accent, false)
}

fn range_slider_impl(
    ui: &mut egui::Ui,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    accent: Color32,
    tooltip: bool,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let mut changed = false;
    if enabled
        && (response.dragged() || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let t = ((pointer.x - rect.left() - 6.0) / (rect.width() - 12.0)).clamp(0.0, 1.0);
        let raw = min + t * (max - min);
        let snapped = if step > 0.0 {
            (raw / step).round() * step
        } else {
            raw
        };
        let next = snapped.clamp(min, max);
        if (next - *value).abs() > 1e-6 {
            *value = next;
            changed = true;
        }
    }

    let alpha = if enabled { 1.0 } else { 0.5 };
    let painter = ui.painter();
    let y = rect.center().y;
    let track = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 6.0, y - 2.0),
        egui::pos2(rect.right() - 6.0, y + 2.0),
    );
    painter.rect_filled(
        track,
        egui::CornerRadius::same(2),
        crate::theme::RANGE_TRACK.linear_multiply(alpha),
    );

    let t = if (max - min).abs() > f32::EPSILON {
        ((*value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = rect.left() + 6.0 + (rect.width() - 12.0) * t;
    painter.circle_filled(egui::pos2(x, y), 6.5, accent.linear_multiply(alpha));

    if tooltip {
        let _ = response.on_hover_text(format!("{value:.2}"));
    }
    changed
}

/// Fraction in `0..=1` for a pointer x-position over `rect` (0 at the left
/// edge, 1 at the right), clamped. Degenerate rects (width <= EPSILON —
/// e.g. a not-yet-laid-out frame) and non-finite pointers yield `0.5` so
/// the divider stays centered instead of pinning to an edge.
#[must_use]
pub(crate) fn split_fraction_at(pointer_x: f32, rect: egui::Rect) -> f32 {
    if rect.width() <= f32::EPSILON || !pointer_x.is_finite() {
        return 0.5;
    }
    ((pointer_x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}

/// X coordinate of the divider for a stored `fraction` (clamped to
/// `0..=1`; non-finite fractions fall back to the center) inside `rect`.
#[must_use]
pub(crate) fn split_handle_x(rect: egui::Rect, fraction: f32) -> f32 {
    let t = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.5
    };
    rect.left() + rect.width() * t
}

/// Clip rect covering the right-hand part of `rect`: from the divider at
/// `fraction` to the right edge (the "after" side of a split comparison).
#[must_use]
pub(crate) fn split_after_clip_rect(rect: egui::Rect, fraction: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(split_handle_x(rect, fraction), rect.top()),
        rect.right_bottom(),
    )
}

/// Size fitting an `img_w`x`img_h` image inside
/// `available_width` x `max_height`, preserving aspect. Any non-positive
/// or non-finite input (or a zero image dimension) yields `Vec2::ZERO`.
#[must_use]
pub(crate) fn aspect_fit_size(
    available_width: f32,
    max_height: f32,
    img_w: u32,
    img_h: u32,
) -> egui::Vec2 {
    if img_w == 0
        || img_h == 0
        || !available_width.is_finite()
        || !max_height.is_finite()
        || available_width <= 0.0
        || max_height <= 0.0
    {
        return egui::Vec2::ZERO;
    }
    let scale = (available_width / img_w as f32).min(max_height / img_h as f32);
    egui::vec2(img_w as f32 * scale, img_h as f32 * scale)
}

/// Joins a badge `label` and its `dims` ("Before · 2048×2048"), skipping
/// whichever part is empty.
fn split_badge_text(label: &str, dims: &str) -> String {
    match (label.is_empty(), dims.is_empty()) {
        (true, _) => dims.to_owned(),
        (_, true) => label.to_owned(),
        (false, false) => format!("{label} · {dims}"),
    }
}

/// Badge footprint (text + padding) for a split-comparison label, or
/// `Vec2::ZERO` when the text is empty.
fn split_badge_size(painter: &egui::Painter, text: &str) -> egui::Vec2 {
    if text.is_empty() {
        return egui::Vec2::ZERO;
    }
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.0),
        crate::theme::TEXT,
    );
    galley.size() + egui::vec2(12.0, 6.0)
}

/// Paints one badge (label + dims) in a top corner of `image_rect` over a
/// translucent theme-dark backing (`SIDEBAR_BG` at ~62% alpha), so the
/// text stays readable over bright textures. `size` comes from
/// [`split_badge_size`]; `shift_down` drops the badge a row when the
/// opposite corner badge would collide (narrow, tall images).
fn paint_split_badge(
    painter: &egui::Painter,
    image_rect: egui::Rect,
    text: &str,
    size: egui::Vec2,
    align_right: bool,
    shift_down: f32,
) {
    if text.is_empty() || size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    let min = if align_right {
        egui::pos2(
            image_rect.right() - 6.0 - size.x,
            image_rect.top() + 6.0 + shift_down,
        )
    } else {
        egui::pos2(image_rect.left() + 6.0, image_rect.top() + 6.0 + shift_down)
    };
    let badge_rect = egui::Rect::from_min_size(min, size);
    painter.rect_filled(
        badge_rect,
        egui::CornerRadius::same(4),
        crate::theme::SIDEBAR_BG.linear_multiply(0.62),
    );
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.0),
        crate::theme::TEXT,
    );
    painter.galley(
        badge_rect.left_top() + egui::vec2(6.0, 3.0),
        galley,
        crate::theme::TEXT,
    );
}

/// Before/after image comparison: both textures share one aspect-fitted,
/// horizontally centered image rect (full available width, height capped
/// at `max_height`; the before/after pair shares aspect, so the size
/// comes from `before`). `before` fills the rect, `after` is clipped to
/// the right of a draggable vertical divider, with label+dims badges in
/// the top corners. `fraction` (0 = all before, 1 = all after) is owned
/// by the caller; labels arrive already translated. Pressing anywhere on
/// the image moves the divider there on the press frame itself. Returns
/// `true` when `fraction` changed. Zero-sized textures allocate no height.
pub fn split_image_compare(
    ui: &mut egui::Ui,
    before: &egui::TextureHandle,
    after: &egui::TextureHandle,
    before_label: &str,
    after_label: &str,
    before_dims: &str,
    after_dims: &str,
    fraction: &mut f32,
    max_height: f32,
) -> bool {
    let available_width = ui.available_width();
    let [raw_w, raw_h] = before.size();
    let fitted = aspect_fit_size(
        available_width,
        max_height,
        u32::try_from(raw_w).unwrap_or(u32::MAX),
        u32::try_from(raw_h).unwrap_or(u32::MAX),
    );
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(available_width.max(0.0), fitted.y), sense);
    if fitted.x <= 0.0 || fitted.y <= 0.0 {
        return false;
    }

    // Keep the stored fraction usable even if a caller persisted garbage.
    *fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.5
    };
    // Letterboxed horizontally inside the allocation (tall images); the
    // pointer maps onto this rect, not the allocation.
    let offset_x = ((rect.width() - fitted.x) * 0.5).max(0.0);
    let image_rect = egui::Rect::from_min_size(rect.min + egui::vec2(offset_x, 0.0), fitted);

    let mut changed = false;
    // Direct-manipulation surface (unlike `range_slider`, whose value only
    // matters on release): `is_pointer_button_down_on` is true from the
    // press frame, so press-and-hold jumps the divider immediately instead
    // of waiting out egui's click-vs-drag decision (movement past ~6pt or
    // release), which reads as a frozen slider while the pointer is held.
    if enabled
        && (response.is_pointer_button_down_on() || response.dragged() || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let next = split_fraction_at(pointer.x, image_rect);
        if (next - *fraction).abs() > 1e-6 {
            *fraction = next;
            changed = true;
        }
    }
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
    } else {
        response
    };
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    let painter = ui.painter();
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    // Backdrop for alpha textures, then before full-bleed and after
    // clipped right of the divider; border last so images don't cover it
    // (square corners: the painted images are square too).
    painter.rect_filled(
        image_rect,
        egui::CornerRadius::same(0),
        crate::theme::PANEL_BG,
    );
    painter.image(before.id(), image_rect, uv, Color32::WHITE);
    painter
        .with_clip_rect(split_after_clip_rect(image_rect, *fraction))
        .image(after.id(), image_rect, uv, Color32::WHITE);
    painter.rect(
        image_rect,
        egui::CornerRadius::same(0),
        Color32::TRANSPARENT,
        Stroke::new(1.0, crate::theme::BORDER),
        StrokeKind::Inside,
    );

    // Divider with a light halo under the accent line/knob so it stays
    // visible over bright or accent-colored textures.
    let handle_x = split_handle_x(image_rect, *fraction);
    let ends = [
        egui::pos2(handle_x, image_rect.top()),
        egui::pos2(handle_x, image_rect.bottom()),
    ];
    painter.line_segment(ends, Stroke::new(4.0, crate::theme::TEXT));
    painter.line_segment(ends, Stroke::new(2.0, crate::theme::ACCENT));
    let center = egui::pos2(handle_x, image_rect.center().y);
    painter.circle_filled(center, 10.5, crate::theme::TEXT);
    painter.circle_filled(center, 8.5, crate::theme::ACCENT);

    let before_text = split_badge_text(before_label, before_dims);
    let after_text = split_badge_text(after_label, after_dims);
    let before_size = split_badge_size(painter, &before_text);
    let after_size = split_badge_size(painter, &after_text);
    paint_split_badge(painter, image_rect, &before_text, before_size, false, 0.0);
    // Narrow (tall) images: drop the right badge below the left one
    // instead of painting over it.
    let right_badge_left = image_rect.right() - 6.0 - after_size.x;
    let left_badge_right = image_rect.left() + 6.0 + before_size.x;
    let after_shift = if right_badge_left < left_badge_right + 4.0 {
        before_size.y + 4.0
    } else {
        0.0
    };
    paint_split_badge(
        painter,
        image_rect,
        &after_text,
        after_size,
        true,
        after_shift,
    );
    changed
}

pub fn select_placeholder(ui: &mut egui::Ui, value: &str, hint: &str) {
    select_placeholder_sized(ui, ui.available_width(), value, hint);
}

pub fn select_placeholder_sized(ui: &mut egui::Ui, width: f32, value: &str, hint: &str) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::hover());

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        crate::theme::PANEL_BG,
        Stroke::new(1.0, crate::theme::BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        rect.left_center() + egui::vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        value,
        FontId::proportional(13.0),
        crate::theme::TEXT,
    );
    painter.text(
        rect.right_center() - egui::vec2(8.0, 0.0),
        Align2::RIGHT_CENTER,
        icons::CARET_DOWN,
        FontId::proportional(13.0),
        crate::theme::TEXT_MUTED,
    );

    response.on_hover_text(hint);
}

/// Selector compacto del idioma de la interfaz. Devuelve el idioma elegido.
/// Alto fijo de botón común (30 px, [`SMALL_ICON_BUTTON_SIZE`]): el `ComboBox`
/// de egui no acepta alto de botón (su `height()` es el del desplegable), así
/// que el alto extra va solo en `button_padding.y` dentro de un ámbito; la
/// fuente del texto y la lista desplegable no cambian. El `horizontal_top`
/// externo importa: el `horizontal` interno del `ComboBox` asume el alto de
/// interacción (18 px) y egui lo centra en la fila, lo que desplazaría el
/// combo `(30 − 18) / 2 = 6 px` hacia abajo frente a un botón de 30 px.
pub fn language_combo(
    ui: &mut egui::Ui,
    width: f32,
    selected: crate::i18n::Locale,
) -> Option<crate::i18n::Locale> {
    let mut next = selected;
    ui.scope(|ui| {
        let text_height = ui
            .painter()
            .layout_no_wrap(
                selected.native_name().to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                Color32::TRANSPARENT,
            )
            .size()
            .y;
        let content_height = text_height.max(ui.spacing().icon_width);
        let natural_height = content_height + 2.0 * ui.spacing().button_padding.y;
        if natural_height < SMALL_ICON_BUTTON_SIZE {
            ui.spacing_mut().button_padding.y += (SMALL_ICON_BUTTON_SIZE - natural_height) * 0.5;
        }
        ui.horizontal_top(|ui| {
            egui::ComboBox::from_id_salt("ui-language-combo")
                .width(width)
                .selected_text(selected.native_name())
                .show_ui(ui, |ui| {
                    for locale in crate::i18n::Locale::all() {
                        ui.selectable_value(&mut next, locale, locale.native_name());
                    }
                });
        });
    });
    (next != selected).then_some(next)
}

/// Botón compacto del idioma (muestra el idioma al que se cambiaría).
pub fn language_button(ui: &mut egui::Ui, width: f32, label: &str, tooltip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

    let hovered = response.hovered();
    let fill = Color32::from_rgb(0x0f, 0x11, 0x20);
    let border = if hovered {
        Color32::from_rgb(0x47, 0x55, 0x69)
    } else {
        crate::theme::BORDER
    };
    let text_color = if hovered {
        Color32::from_rgb(0xcb, 0xd5, 0xe1)
    } else {
        Color32::from_rgb(0x94, 0xa3, 0xb8)
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        text_color,
    );

    let response = response.on_hover_text(tooltip);
    response.clicked()
}

// ---------------------------------------------------------------------------
// Controles interactivos (barra derecha funcional)
// ---------------------------------------------------------------------------

/// Switch de Bootstrap interactivo. Devuelve `true` si cambió.
pub fn switch_value(ui: &mut egui::Ui, value: &mut bool, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 18.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let mut changed = false;
    if enabled && response.clicked() {
        *value = !*value;
        changed = true;
    }

    let alpha = if enabled { 1.0 } else { 0.55 };
    let painter = ui.painter();
    let fill = if *value {
        crate::theme::CONTROL_BLUE
    } else {
        crate::theme::SWITCH_OFF
    };
    painter.rect_filled(
        rect,
        egui::CornerRadius::same(9),
        fill.linear_multiply(alpha),
    );

    let cx = if *value {
        rect.right() - 9.0
    } else {
        rect.left() + 9.0
    };
    painter.circle_filled(
        egui::pos2(cx, rect.center().y),
        7.0,
        Color32::WHITE.linear_multiply(alpha),
    );

    // Sin tooltip para los controles habilitados: solo se usa para explicar
    // por qué un control deshabilitado no se puede pulsar.
    if !hint.is_empty() {
        let _ = response.on_hover_text(hint);
    }
    changed
}

/// Checkbox cuadrado estilo Bootstrap (`.form-check-input`): caja redondeada
/// con borde, relleno azul y check blanco al marcarse. Devuelve la respuesta
/// del control; `changed()` indica si se alternó.
pub fn check_value(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: impl Into<egui::WidgetText>,
    hint: &str,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let galley = label.into().into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    const BOX: f32 = 16.0;
    const GAP: f32 = 6.0;
    let height = BOX.max(galley.size().y);
    let (rect, mut response) =
        ui.allocate_exact_size(egui::vec2(BOX + GAP + galley.size().x, height), sense);
    if enabled {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            *value = !*value;
            response.mark_changed();
        }
    }

    let alpha = if enabled { 1.0 } else { 0.55 };
    let hover = enabled && response.hovered();
    let box_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - BOX * 0.5),
        egui::vec2(BOX, BOX),
    );
    let fill = if *value {
        crate::theme::CONTROL_BLUE
    } else {
        crate::theme::INPUT_BG
    };
    let border = if *value {
        crate::theme::CONTROL_BLUE
    } else if hover {
        crate::theme::TEXT_MUTED
    } else {
        crate::theme::BORDER
    };
    let painter = ui.painter().clone();
    painter.rect_filled(
        box_rect,
        egui::CornerRadius::same(4),
        fill.linear_multiply(alpha),
    );
    painter.rect_stroke(
        box_rect,
        egui::CornerRadius::same(4),
        Stroke::new(1.0, border.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    if *value {
        let point =
            |x: f32, y: f32| egui::pos2(box_rect.left() + BOX * x, box_rect.top() + BOX * y);
        painter.add(egui::Shape::line(
            vec![point(0.22, 0.55), point(0.42, 0.75), point(0.78, 0.30)],
            Stroke::new(2.0, Color32::WHITE.linear_multiply(alpha)),
        ));
    }
    painter.galley(
        egui::pos2(
            box_rect.right() + GAP,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        crate::theme::TEXT_MUTED,
    );

    if !hint.is_empty() {
        response = response.on_hover_text(hint);
    }
    response
}

/// Icono cuadrado interactivo. Devuelve `true` si se pulsó.
pub fn icon_toggle_value(ui: &mut egui::Ui, icon: &str, value: &mut bool, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let mut changed = false;
    if enabled && response.clicked() {
        *value = !*value;
        changed = true;
    }

    let (fill, stroke, color) = if *value {
        (
            crate::theme::INFO,
            crate::theme::INFO,
            crate::theme::WARNING_TEXT,
        )
    } else {
        (
            Color32::TRANSPARENT,
            crate::theme::OUTLINE_SECONDARY,
            crate::theme::OUTLINE_SECONDARY,
        )
    };
    let alpha = if enabled { 1.0 } else { 0.55 };

    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(14.0),
        color.linear_multiply(alpha),
    );

    let _ = response.on_hover_text(hint);
    changed
}

/// Pastilla interactiva. Devuelve `true` si se pulsó.
pub fn pill_button_click(ui: &mut egui::Ui, label: &str, active: bool, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let font = FontId::proportional(12.0);
    let text_color = if active {
        crate::theme::WARNING_TEXT
    } else {
        crate::theme::OUTLINE_SECONDARY
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_color);
    let width = galley.size().x + 16.0;

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let (fill, stroke) = if active {
        (crate::theme::INFO, crate::theme::INFO)
    } else {
        (Color32::TRANSPARENT, crate::theme::OUTLINE_SECONDARY)
    };
    let alpha = if enabled { 1.0 } else { 0.55 };

    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        text_color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Fila de pastillas interactiva: devuelve el índice pulsado.
pub fn tier_row_choice(ui: &mut egui::Ui, tiers: &[(&str, bool)], hint: &str) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (index, (label, active)) in tiers.iter().enumerate() {
            if pill_button_click(ui, label, *active, hint) {
                clicked = Some(index);
            }
        }
    });
    clicked
}

/// Lado (ancho = alto) del botón de icono pequeño del catálogo. Los campos
/// pegados a uno de estos botones usan este alto para alinearse con él.
pub const SMALL_ICON_BUTTON_SIZE: f32 = 30.0;

/// Botón pequeño de acción interactivo. Devuelve `true` si se pulsó.
pub fn small_icon_button_click(ui: &mut egui::Ui, icon: &str, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(SMALL_ICON_BUTTON_SIZE, SMALL_ICON_BUTTON_SIZE),
        sense,
    );
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.55 };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        Color32::TRANSPARENT,
        Stroke::new(1.0, crate::theme::INFO.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(15.0),
        crate::theme::INFO.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Botón de icono 30×30 con relleno sólido (play/stop de animación).
pub fn solid_icon_button_click(
    ui: &mut egui::Ui,
    icon: &str,
    hint: &str,
    fill: Color32,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.4 };
    let drawn = if enabled && response.hovered() {
        fill.linear_multiply(0.85)
    } else {
        fill
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        drawn.linear_multiply(alpha),
        Stroke::new(1.0, drawn.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(14.0),
        Color32::WHITE.linear_multiply(alpha),
    );
    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Botón ancho interactivo. Devuelve `true` si se pulsó.
pub fn wide_button_click_sized(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    color: Color32,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.55 };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        Color32::TRANSPARENT,
        Stroke::new(1.0, color.linear_multiply(alpha)),
        StrokeKind::Inside,
    );

    let text = if icon.is_empty() {
        label.to_owned()
    } else {
        format!("{icon}  {label}")
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    if !hint.is_empty() {
        let _ = response.on_hover_text(format!("{label} — {hint}"));
    }
    clicked
}

/// Botón ancho sólido (relleno opaco) interactivo. Devuelve `true` si se pulsó.
/// Igual que [`wide_button_click_sized`] (ancho dado, alto 30, icono+etiqueta
/// centrados) pero con relleno `fill`: en hover el relleno se oscurece un 15 %
/// (derivado del propio color) y el borde es un tono más oscuro que el relleno.
/// El texto va en `text_color` (p. ej. un token oscuro sobre rellenos claros
/// como [`crate::theme::INFO`]).
pub fn wide_button_solid_sized(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    fill: Color32,
    text_color: Color32,
) -> bool {
    wide_button_solid_sized_font(
        ui,
        width,
        icon,
        label,
        hint,
        fill,
        text_color,
        FontId::proportional(13.0),
        false,
    )
}

/// Igual que [`wide_button_solid_sized`] pero con la fuente bold del tema
/// (`rai-bold`, icono incluido) y el borde del mismo color que el relleno,
/// para un bloque sólido uniforme.
pub fn wide_button_solid_bold_sized(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    fill: Color32,
    text_color: Color32,
) -> bool {
    wide_button_solid_sized_font(
        ui,
        width,
        icon,
        label,
        hint,
        fill,
        text_color,
        FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn wide_button_solid_sized_font(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    fill: Color32,
    text_color: Color32,
    font: FontId,
    border_same_as_fill: bool,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.55 };
    let drawn_fill = if enabled && response.hovered() {
        fill.linear_multiply(0.85)
    } else {
        fill
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        drawn_fill.linear_multiply(alpha),
        Stroke::new(
            1.0,
            drawn_fill.linear_multiply(if border_same_as_fill {
                alpha
            } else {
                0.8 * alpha
            }),
        ),
        StrokeKind::Inside,
    );

    let text = if icon.is_empty() {
        label.to_owned()
    } else {
        format!("{icon}  {label}")
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        text_color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    if !hint.is_empty() {
        let _ = response.on_hover_text(format!("{label} — {hint}"));
    }
    clicked
}

/// Color de un botón de modal según la acción que ejecuta.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModalButtonStyle {
    /// Acción principal (aplicar, confirmar, importar): verde.
    Primary,
    /// Acción destructiva (limpiar): rojo.
    Danger,
    /// Descartar o cerrar: sin relleno.
    Secondary,
}

/// Botón de modal con icono y color por acción. Devuelve `true` si se pulsó.
///
/// Se pinta a mano (como el resto de botones anchos) para centrar icono + texto
/// y controlar el relleno de hover; `egui::Button` alinea a la izquierda al
/// estirarse y no cambia el `fill` personalizado al pasar el ratón.
pub fn modal_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    style: ModalButtonStyle,
    width: f32,
    enabled: bool,
) -> bool {
    modal_button_font(
        ui,
        icon,
        label,
        style,
        width,
        enabled,
        FontId::proportional(13.0),
    )
}

/// Igual que `modal_button` pero con la fuente bold del tema.
pub fn modal_button_bold(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    style: ModalButtonStyle,
    width: f32,
    enabled: bool,
) -> bool {
    modal_button_font(
        ui,
        icon,
        label,
        style,
        width,
        enabled,
        FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
    )
}

/// Botón de modal con el icono centrado y dos líneas de texto apiladas
/// (acción principal partida, p. ej. «Importar en» / «esta categoría»).
pub fn modal_button_stacked(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    style: ModalButtonStyle,
    size: egui::Vec2,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.45 };
    let (fill, stroke, text_color) = modal_button_palette(style, hovered);

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    let color = text_color.linear_multiply(alpha);
    let center = rect.center();
    painter.text(
        egui::pos2(center.x, rect.min.y + size.y * 0.30),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(19.0),
        color,
    );
    for (offset, line) in [(0.60, top), (0.80, bottom)] {
        painter.text(
            egui::pos2(center.x, rect.min.y + size.y * offset),
            Align2::CENTER_CENTER,
            line,
            FontId::proportional(12.5),
            color,
        );
    }

    enabled && response.clicked()
}

/// Card-sized action for a grid of resource cards: `top` text above, the
/// centered icon and `bottom` text below, inside a filled card with the same
/// footprint as a resource card. Returns `true` if it was clicked.
pub fn action_card_stacked(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    style: ModalButtonStyle,
    size: egui::Vec2,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.45 };
    let (fill, stroke, text_color) = modal_button_palette(style, hovered);

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(8),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    let color = text_color.linear_multiply(alpha);
    let center = rect.center();
    painter.text(
        egui::pos2(center.x, rect.min.y + size.y * 0.20),
        Align2::CENTER_CENTER,
        top,
        FontId::proportional(12.5),
        color,
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(26.0),
        color,
    );
    painter.text(
        egui::pos2(center.x, rect.min.y + size.y * 0.80),
        Align2::CENTER_CENTER,
        bottom,
        FontId::proportional(12.5),
        color,
    );

    enabled && response.clicked()
}

/// Colores (relleno, borde, texto) de un botón de modal según su acción.
fn modal_button_palette(style: ModalButtonStyle, hovered: bool) -> (Color32, Color32, Color32) {
    match style {
        ModalButtonStyle::Primary => {
            let fill = if hovered {
                crate::theme::SUCCESS_HOVER
            } else {
                crate::theme::SUCCESS
            };
            (fill, fill, Color32::WHITE)
        }
        ModalButtonStyle::Danger => {
            let fill = if hovered {
                crate::theme::DANGER_HOVER
            } else {
                crate::theme::DANGER
            };
            (fill, fill, Color32::WHITE)
        }
        // Botón secundario: fondo gris, sin borde y texto blanco (también en hover).
        ModalButtonStyle::Secondary => {
            let fill = if hovered {
                crate::theme::SECONDARY_HOVER
            } else {
                crate::theme::OUTLINE_SECONDARY
            };
            (fill, Color32::TRANSPARENT, Color32::WHITE)
        }
    }
}

fn modal_button_font(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    style: ModalButtonStyle,
    width: f32,
    enabled: bool,
    font: FontId,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.45 };

    let (fill, stroke, text_color) = modal_button_palette(style, hovered);

    let text = if icon.is_empty() {
        label.to_owned()
    } else {
        format!("{icon}  {label}")
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        text_color.linear_multiply(alpha),
    );

    enabled && response.clicked()
}

/// Fila horizontal con los hijos alineados a la parte superior.
///
/// `ui.horizontal()` alinea los hijos al centro del eje transversal: al meter
/// tarjetas de distinta altura, el row crece hacia abajo y cada tarjeta queda
/// más baja que la anterior (efecto escalera). Esta variante conserva el
/// `initial_size` pequeño de `horizontal()` pero fuerza `Align::Min`, así el
/// row solo ocupa la altura real de su contenido.
pub fn top_row<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let initial = egui::vec2(
        ui.available_size_before_wrap().x,
        ui.spacing().interact_size.y,
    );
    ui.allocate_ui_with_layout(
        initial,
        egui::Layout::left_to_right(Align::Min),
        add_contents,
    )
}

/// Pestaña con aspecto de `.nav-tabs` de Bootstrap (texto + borde inferior).
pub fn modal_tab(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    modal_tab_sized(ui, label, active, 110.0)
}

/// Igual que [`modal_tab`] con un ancho concreto; las modales con muchas
/// pestañas las reparten para que quepan en una sola fila.
pub fn modal_tab_sized(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> bool {
    modal_tab_impl(ui, None, label, active, width)
}

/// Igual que [`modal_tab_sized`] con un icono delante del texto.
pub fn modal_tab_icon_sized(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    active: bool,
    width: f32,
) -> bool {
    modal_tab_impl(ui, Some(icon), label, active, width)
}

fn modal_tab_impl(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    label: &str,
    active: bool,
    width: f32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
    let painter = ui.painter();
    let text = match icon {
        Some(icon) => format!("{icon} {label}"),
        None => label.to_owned(),
    };
    painter.text(
        rect.center() - egui::vec2(0.0, 2.0),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        if active {
            crate::theme::TEXT
        } else {
            crate::theme::TEXT_MUTED
        },
    );
    painter.line_segment(
        [
            egui::pos2(rect.min.x, rect.max.y - 1.0),
            egui::pos2(rect.max.x, rect.max.y - 1.0),
        ],
        Stroke::new(
            if active { 2.0 } else { 1.0 },
            if active {
                crate::theme::INFO
            } else {
                crate::theme::BORDER
            },
        ),
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Separación entre el texto y una tecla resaltada (egui recorta los espacios
/// de extremo al maquetar cada segmento).
const KEY_HINT_GAP: f32 = 5.0;
/// Margen horizontal dentro de la caja de una tecla.
const KEY_CAP_PADDING: f32 = 7.0;

/// Divide un mensaje en texto y teclas. Las teclas se marcan entre corchetes,
/// p. ej. `"[ESC] para salir"`; un `[` sin `]` se deja como texto literal.
fn key_hint_spans(text: &str) -> Vec<(String, bool)> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        if !before.is_empty() {
            spans.push((before.to_owned(), false));
        }
        match after.split_once(']') {
            Some((key, tail)) => {
                if !key.is_empty() {
                    spans.push((key.to_owned(), true));
                }
                rest = tail;
            }
            None => {
                spans.push((format!("[{after}"), false));
                rest = "";
            }
        }
    }
    if !rest.is_empty() {
        spans.push((rest.to_owned(), false));
    }
    spans
}

/// Aviso flotante sobre el viewport. El texto puede marcar teclas entre
/// corchetes (`"[ESC] para salir"`): cada tecla se pinta como una tecla física,
/// con caja negra redondeada, borde tenue y leyenda en negrita.
pub fn viewport_notification(
    ui: &mut egui::Ui,
    anchor: egui::Align2,
    pos: egui::Pos2,
    max_width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) {
    viewport_notification_with_alpha(ui, anchor, pos, max_width, text, font, color, 1.0);
}

/// Como [`viewport_notification`], pero escalando la opacidad de toda la
/// píldora (fondo, keycaps y texto) por `alpha` (0.0..=1.0). Sirve para
/// pulsar el aviso sin cambiar su tamaño ni su estilo.
#[allow(clippy::too_many_arguments)]
pub fn viewport_notification_with_alpha(
    ui: &mut egui::Ui,
    anchor: egui::Align2,
    pos: egui::Pos2,
    max_width: f32,
    text: &str,
    font: FontId,
    color: Color32,
    alpha: f32,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    let color = color.linear_multiply(alpha);
    let key_font = FontId::new(font.size - 1.0, egui::FontFamily::Name("rai-bold".into()));
    let spans = key_hint_spans(text);
    let painter = ui.painter();

    let galley_for = |s: &str, is_key: bool| {
        let f = if is_key { &key_font } else { &font };
        painter.layout_no_wrap(s.to_owned(), f.clone(), color)
    };
    let text_width: f32 = spans
        .iter()
        .enumerate()
        .map(|(i, (s, is_key))| {
            galley_for(s, *is_key).size().x
                + if *is_key { KEY_CAP_PADDING * 2.0 } else { 0.0 }
                + if i > 0 { KEY_HINT_GAP } else { 0.0 }
        })
        .sum();

    let width = (text_width + 28.0).min(max_width).max(1.0);
    let background = anchor.anchor_size(pos, egui::vec2(width, 34.0));
    painter.rect_filled(
        background,
        egui::CornerRadius::same(6),
        egui::Color32::from_black_alpha((150.0 * alpha) as u8),
    );

    let mut x = background.center().x - text_width * 0.5;
    for (i, (s, is_key)) in spans.iter().enumerate() {
        if i > 0 {
            x += KEY_HINT_GAP;
        }
        let galley = galley_for(s, *is_key);
        if *is_key {
            let cap = egui::Rect::from_center_size(
                egui::pos2(
                    x + galley.size().x * 0.5 + KEY_CAP_PADDING,
                    background.center().y,
                ),
                egui::vec2(galley.size().x + KEY_CAP_PADDING * 2.0, font.size + 9.0),
            );
            painter.rect_filled(
                cap,
                egui::CornerRadius::same(4),
                egui::Color32::from_black_alpha((235.0 * alpha) as u8),
            );
            painter.rect_stroke(
                cap,
                egui::CornerRadius::same(4),
                Stroke::new(1.0, Color32::from_white_alpha((45.0 * alpha) as u8)),
                StrokeKind::Inside,
            );
            painter.galley(cap.center() - galley.size() * 0.5, galley, color);
            x = cap.max.x;
        } else {
            painter.galley(
                egui::pos2(x, background.center().y - galley.size().y * 0.5),
                galley.clone(),
                color,
            );
            x += galley.size().x;
        }
    }
}

/// Semántica visual de un aviso flotante (éxito / error / info).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
}

/// Aviso flotante animado que no empuja el layout. Devuelve `false` al expirar.
pub fn floating_toast(
    ui: &mut egui::Ui,
    kind: ToastKind,
    text: &str,
    start_time: &mut Option<f64>,
) -> bool {
    const FADE_IN: f32 = 0.22;
    const HOLD: f32 = 2.6;
    const FADE_OUT: f32 = 0.55;
    const TOTAL: f32 = FADE_IN + HOLD + FADE_OUT;

    let now = ui.ctx().input(|input| input.time);
    let started = *start_time.get_or_insert(now);
    let elapsed = (now - started) as f32;
    if elapsed >= TOTAL {
        return false;
    }

    ui.ctx().request_repaint();
    let (accent, icon) = match kind {
        ToastKind::Success => (crate::theme::SUCCESS, icons::CHECK),
        ToastKind::Error => (crate::theme::DANGER, icons::WARNING),
        ToastKind::Info => (crate::theme::INFO, icons::INFO),
    };
    let alpha = if elapsed < FADE_IN {
        (elapsed / FADE_IN).clamp(0.0, 1.0)
    } else if elapsed < FADE_IN + HOLD {
        1.0
    } else {
        (1.0 - (elapsed - FADE_IN - HOLD) / FADE_OUT).clamp(0.0, 1.0)
    };
    let slide = (1.0 - alpha).powi(2) * -22.0;
    let pulse = 0.55 + 0.45 * ((now as f32) * 6.0).sin().abs();

    egui::Area::new(egui::Id::new("rai_floating_toast"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 14.0 + slide))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            let font = FontId::new(14.0, egui::FontFamily::Name("rai-bold".into()));
            let galley = ui.painter().layout_no_wrap(
                format!("{icon}  {text}"),
                font.clone(),
                crate::theme::TEXT.linear_multiply(alpha),
            );
            let size = egui::vec2(galley.size().x + 36.0, 44.0);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(
                rect.translate(egui::vec2(0.0, 3.0)),
                egui::CornerRadius::same(10),
                egui::Color32::from_black_alpha((90.0 * alpha) as u8),
            );
            painter.rect_filled(
                rect,
                egui::CornerRadius::same(10),
                crate::theme::PANEL_BG.linear_multiply(alpha.max(0.15)),
            );
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(10),
                Stroke::new(2.0, accent.linear_multiply(alpha * pulse)),
                StrokeKind::Inside,
            );
            painter.rect_filled(
                egui::Rect::from_min_size(rect.min, egui::vec2(6.0, rect.height())),
                egui::CornerRadius {
                    nw: 10,
                    sw: 10,
                    ne: 0,
                    se: 0,
                },
                accent.linear_multiply(alpha),
            );
            painter.galley(
                egui::pos2(rect.min.x + 18.0, rect.center().y - galley.size().y * 0.5),
                galley,
                crate::theme::TEXT,
            );
        });
    true
}

/// Marco de cuerpo de modal nativa: fondo `PANEL_BG` y padding 16.
pub fn modal_panel<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(crate::theme::PANEL_BG)
        .inner_margin(egui::Margin::same(16))
        .show(ui, add_contents)
}

/// Título de modal (15 px, strong, `TEXT`). No uses `ui.heading`.
pub fn modal_title(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(15.0)
            .strong()
            .color(crate::theme::TEXT),
    );
}

/// Párrafo de cuerpo de modal (13 px, `TEXT`).
pub fn body_text(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(crate::theme::TEXT));
}

/// Texto de error/aviso en `theme::DANGER` (13 px). No uses `ui.colored_label`.
pub fn danger_text(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(crate::theme::DANGER));
}

/// Campo de texto de una línea con fondo `INPUT_BG`. Altura 26 px.
pub fn text_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    text_field_sized(ui, ui.available_width(), text, hint)
}

/// Igual que `text_field` con ancho explícito.
pub fn text_field_sized(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    text_field_sized_height(ui, width, 26.0, text, hint)
}

/// Igual que `text_field_sized` con alto explícito (p. ej. el alto de un
/// botón de icono adyacente, [`SMALL_ICON_BUTTON_SIZE`]).
pub fn text_field_sized_height(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    text_field_impl(ui, width, height, text, hint, None)
}

/// Campo de texto con identidad estable (`id_salt` explícito).
///
/// El id automático de egui depende de la posición del widget en la jerarquía:
/// si una lista reordena/inserta filas, el estado interno (cursor) se recrea
/// y salta al final del texto. Con `id_salt` el cursor sobrevive a esos
/// cambios; úsalo para campos dentro de listas que se reemiten por frame.
pub fn text_field_with_id_salt(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    hint: &str,
    id_salt: &str,
) -> egui::Response {
    text_field_with_id_salt_sized_height(ui, width, 26.0, text, hint, id_salt)
}

/// Igual que [`text_field_with_id_salt`] con alto explícito (p. ej. el alto
/// de un botón de icono adyacente, [`SMALL_ICON_BUTTON_SIZE`]).
pub fn text_field_with_id_salt_sized_height(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &mut String,
    hint: &str,
    id_salt: &str,
) -> egui::Response {
    text_field_impl(ui, width, height, text, hint, Some(id_salt))
}

/// Painter a opacidad plena sobre la misma capa que el `Ui`.
///
/// `add_enabled_ui(false, …)` multiplica la opacidad del painter del ámbito
/// por `Visuals::disabled_alpha` (0.5 en el tema oscuro), así que todo lo
/// pintado dentro sale atenuado hacia el panel: fondo y texto del campo
/// bloqueado se funden con el fondo de la ventana. El campo bloqueado se
/// pinta con este painter para que su alfa elegido sea el efectivo y el
/// valor se lea entero; el resto de la app deshabilitada no se toca.
fn full_opacity_painter(ui: &egui::Ui) -> egui::Painter {
    ui.ctx()
        .layer_painter(ui.layer_id())
        .with_clip_rect(ui.clip_rect())
}

/// Campo bloqueado: mismo rectángulo y fuente que el `TextEdit` editable,
/// pero sin interacción y con la paleta `INPUT_*_DISABLED` a opacidad plena.
fn text_field_disabled(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &str,
    hint: &str,
) -> egui::Response {
    // Mismo ancho que el `TextEdit`: nunca más que el disponible (mínimo 24).
    let width = width.min(ui.available_width().max(24.0));
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = full_opacity_painter(ui).with_clip_rect(rect);
    let visuals = &ui.visuals().widgets.inactive;
    painter.rect(
        rect,
        visuals.corner_radius,
        crate::theme::INPUT_BG_DISABLED,
        visuals.bg_stroke,
        StrokeKind::Inside,
    );
    let shown = if text.is_empty() { hint } else { text };
    if !shown.is_empty() {
        let font_id = egui::TextStyle::Body.resolve(ui.style());
        painter.text(
            egui::pos2(rect.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            shown,
            font_id,
            crate::theme::INPUT_TEXT_DISABLED,
        );
    }
    response
}

/// Margen vertical (en px, como los `Margin` de egui) que centra la fila de
/// texto de un campo de una línea dentro de su alto pedido: el `TextEdit`
/// dibuja la fila arriba del margen, así que el centro de la fila coincide
/// con el del campo. Sin aire extra, 0. Lo comparten el campo editable y
/// lectores externos que pintan en su misma fila (p. ej. el ghost de la
/// consola Rhai del editor).
///
/// `floor` a propósito (no round): garantiza
/// `line_height + 2*margin_y ≤ height` siempre — el alto natural del widget
/// nunca supera el alto pedido vía `add_sized`, así un contenedor que
/// descuenta el alto del campo no acumula exceso frame a frame.
#[must_use]
pub fn text_field_margin_y(height: f32, line_height: f32) -> i8 {
    (((height - line_height) * 0.5).max(0.0).floor() as i32).clamp(0, i8::MAX as i32) as i8
}

fn text_field_impl(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &mut String,
    hint: &str,
    id_salt: Option<&str>,
) -> egui::Response {
    if !ui.is_enabled() {
        return text_field_disabled(ui, width, height, text, hint);
    }
    // El `TextEdit` ancla su fila arriba (`LEFT_TOP`) dentro del rect que se
    // le impone con `add_sized`: con un alto mayor que el natural (30px),
    // texto e hint quedaban desplazados hacia arriba. Se compensa con el
    // margen vertical para que la fila quede centrada a cualquier alto.
    let font_id = egui::FontSelection::Default.resolve(ui.style());
    let line_height =
        ui.fonts_mut(|fonts| fonts.row_height(&font_id)) + ui.spacing().extra_text_line_spacing;
    let margin_y = text_field_margin_y(height, line_height);
    let mut edit = egui::TextEdit::singleline(text)
        .desired_width(width)
        .background_color(crate::theme::INPUT_BG)
        .margin(egui::Margin::symmetric(8, margin_y));
    if let Some(id_salt) = id_salt {
        edit = edit.id_salt(id_salt);
    }
    if !hint.is_empty() {
        edit = edit.hint_text(hint.to_owned());
    }
    ui.add_sized([width, height], edit)
}

/// Input numérico. Devuelve `true` al confirmar con Enter o al perder el foco.
pub fn number_input(ui: &mut egui::Ui, width: f32, text: &mut String) -> bool {
    text_field_sized(ui, width, text, "").lost_focus()
}

/// Ancho de la columna de botones ▲/▼ de [`number_input_stepper`].
pub const NUMBER_INPUT_STEPPER_WIDTH: f32 = 18.0;

/// Botón mitad del stepper: mismo estilo que [`small_icon_button_click`]
/// recortado a media altura (transparente, borde `INFO`, icono `INFO`).
fn number_stepper_half(
    ui: &mut egui::Ui,
    icon: &str,
    height: f32,
    enabled: bool,
) -> (egui::Rect, egui::Response) {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(NUMBER_INPUT_STEPPER_WIDTH, height), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.55 };
    // Deshabilitado: painter a opacidad plena para que el alfa 0.55 elegido
    // sea el efectivo (el del ámbito deshabilitado lo volvería a atenuar,
    // como al texto del campo ya corregido en `text_field_disabled`).
    let painter = if enabled {
        ui.painter().clone()
    } else {
        full_opacity_painter(ui)
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(10.0),
        crate::theme::INFO.linear_multiply(alpha),
    );
    (rect, response)
}

/// Ancho de la celda de etiqueta de [`axis_number_input`] (p. ej. «X»).
pub const AXIS_NUMBER_LABEL_WIDTH: f32 = 22.0;

/// Alto fijo del grupo de [`axis_number_input`]: el del campo de texto
/// (26 px, igual que las celdas de eje históricas de la modal de propiedades).
pub const AXIS_NUMBER_HEIGHT: f32 = 26.0;

/// Celda de etiqueta pegada a la izquierda del stepper (grupo Bootstrap).
struct AxisPrefix<'a> {
    label: &'a str,
    color: Color32,
}

/// Resultado del núcleo del stepper: `Committed` ya escribió el texto
/// (paso con su precisión o `format_number` al confirmar/restaurar).
enum StepperOutcome {
    Pending,
    Committed(f32),
}

/// Núcleo común de [`number_input_stepper`], [`number_input_stepper_text`] y
/// [`axis_number_input`]: pinta texto + columna ▲/▼ (y la celda de eje si
/// hay prefijo) y aplica la confirmación al perder foco/Enter o al pulsar
/// ▲/▼. No sincroniza con `value`: eso es trabajo del envoltorio (el
/// `NumberDraft` sincroniza; el texto plano ya lo sincroniza su dueño).
fn number_stepper_core(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
    prefix: Option<AxisPrefix<'_>>,
) -> StepperOutcome {
    let min = if min.is_finite() { min } else { f32::MIN };
    let max = if max.is_finite() { max } else { f32::MAX };
    let (min, max) = if min <= max { (min, max) } else { (max, min) };
    let label_width = if prefix.is_some() {
        AXIS_NUMBER_LABEL_WIDTH
    } else {
        0.0
    };
    let text_width = (width - NUMBER_INPUT_STEPPER_WIDTH - label_width).max(10.0);
    let enabled = ui.is_enabled();
    let mut up_rect = egui::Rect::NOTHING;
    let mut down_rect = egui::Rect::NOTHING;
    let mut label_rect = egui::Rect::NOTHING;
    let mut up_clicked = false;
    let mut down_clicked = false;
    let text_response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if prefix.is_some() {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(AXIS_NUMBER_LABEL_WIDTH, AXIS_NUMBER_HEIGHT),
                    Sense::hover(),
                );
                label_rect = rect;
                // Fondo del grupo tras el campo: tapa las esquinas
                // redondeadas del `TextEdit` en el corte con la celda.
                let group_bg = egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(
                        AXIS_NUMBER_LABEL_WIDTH + text_width + NUMBER_INPUT_STEPPER_WIDTH,
                        AXIS_NUMBER_HEIGHT,
                    ),
                );
                ui.painter().rect_filled(
                    group_bg,
                    egui::CornerRadius::ZERO,
                    crate::theme::INPUT_BG,
                );
            }
            let response = text_field_with_id_salt(ui, text_width, text, "", id_salt);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let (up_r, up_resp) = number_stepper_half(ui, icons::CARET_UP, 13.0, enabled);
                up_rect = up_r;
                up_clicked = enabled && up_resp.clicked();
                let (down_r, down_resp) = number_stepper_half(ui, icons::CARET_DOWN, 13.0, enabled);
                down_rect = down_r;
                down_clicked = enabled && down_resp.clicked();
            });
            response
        })
        .inner;

    // Borde único de la columna (como el de `small_icon_button_click`) con
    // la divisoria entre ambos botones.
    let column = up_rect.union(down_rect);
    if column.is_finite() {
        let alpha = if enabled { 1.0 } else { 0.55 };
        // Mismo criterio que en `number_stepper_half`: el borde deshabilitado
        // usa el alfa 0.55 elegido, sin la atenuación extra del ámbito.
        let painter = if enabled {
            ui.painter().clone()
        } else {
            full_opacity_painter(ui)
        };
        painter.rect(
            column,
            egui::CornerRadius {
                nw: 5,
                ne: 5,
                sw: 5,
                se: 5,
            },
            Color32::TRANSPARENT,
            Stroke::new(1.0, crate::theme::INFO.linear_multiply(alpha)),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                egui::pos2(column.left() + 1.0, column.center().y),
                egui::pos2(column.right() - 1.0, column.center().y),
            ],
            Stroke::new(1.0, crate::theme::INFO.linear_multiply(alpha)),
        );
    }

    // Celda de eje del input-group: fondo propio, etiqueta centrada y borde
    // exterior continuo del grupo completo (se pinta el último para que
    // tape el borde INFO de la columna en el perímetro exterior).
    if let Some(prefix) = &prefix
        && label_rect.is_finite()
    {
        let alpha = if enabled { 1.0 } else { 0.55 };
        let painter = if enabled {
            ui.painter().clone()
        } else {
            full_opacity_painter(ui)
        };
        painter.rect_filled(
            label_rect,
            egui::CornerRadius {
                nw: 5,
                ne: 0,
                sw: 5,
                se: 0,
            },
            crate::theme::INPUT_BG_DISABLED.linear_multiply(alpha),
        );
        painter.text(
            label_rect.center(),
            Align2::CENTER_CENTER,
            prefix.label,
            FontId::proportional(11.0),
            prefix.color.linear_multiply(alpha),
        );
        let group = if column.is_finite() {
            label_rect.union(column)
        } else {
            label_rect.union(text_response.rect)
        };
        if group.is_finite() {
            painter.rect(
                group,
                egui::CornerRadius::same(5),
                Color32::TRANSPARENT,
                Stroke::new(1.0, crate::theme::BORDER.linear_multiply(alpha)),
                StrokeKind::Inside,
            );
            // Separador entre la celda y el campo.
            painter.line_segment(
                [
                    egui::pos2(label_rect.right(), group.top() + 1.0),
                    egui::pos2(label_rect.right(), group.bottom() - 1.0),
                ],
                Stroke::new(1.0, crate::theme::BORDER.linear_multiply(alpha)),
            );
        }
    }

    if up_clicked || down_clicked {
        let direction = if up_clicked { 1.0 } else { -1.0 };
        let next = stepped_from_text(text, value, step, min, max, direction);
        *text = format_stepped_value(next);
        return StepperOutcome::Committed(next);
    }

    if text_response.lost_focus() {
        return match parse_number_text(text) {
            Some(parsed) => {
                let clamped = parsed.clamp(min, max);
                *text = format_number(clamped);
                StepperOutcome::Committed(clamped)
            }
            None => {
                *text = format_number(value);
                StepperOutcome::Committed(value)
            }
        };
    }

    StepperOutcome::Pending
}

/// Input numérico estilo stepper de Bootstrap: campo de texto (alto 26 px,
/// el de [`text_field`]) con dos botones pequeños apilados en vertical a su
/// derecha (▲ arriba, ▼ abajo; la columna suma el mismo alto que el campo).
///
/// Sincroniza el `NumberDraft` con `value` sin pisar lo tecleado. Devuelve el
/// valor confirmado y clampado a `[min, max]` cuando el usuario sale del
/// campo (blur/Enter) con un número válido distinto de `value`, o al pulsar
/// ▲/▼ (un paso sobre lo tecleado o sobre `value`, con clamp; sin
/// autoscroll al mantener, igual que el resto de botones del catálogo).
/// Si el texto es inválido al salir, lo restaura a `value` y devuelve `None`.
/// `width` es el ancho total (texto + columna de botones); `id_salt` es la
/// identidad estable del campo de texto (cursor en listas reemitidas).
pub fn number_input_stepper(
    ui: &mut egui::Ui,
    width: f32,
    draft: &mut NumberDraft,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
) -> Option<f32> {
    draft.sync(value);
    match number_stepper_core(
        ui,
        width,
        &mut draft.text,
        value,
        min,
        max,
        step,
        id_salt,
        None,
    ) {
        StepperOutcome::Pending => None,
        StepperOutcome::Committed(next) => {
            draft.adopt_committed(next);
            if (next - value).abs() > f32::EPSILON {
                Some(next)
            } else {
                None
            }
        }
    }
}

/// Igual que [`number_input_stepper`] pero sobre un texto plano (`String`):
/// el dueño sincroniza el texto con `value` (p. ej. los drafts `String` de
/// la modal de propiedades, que se rellenan al cambiar de entidad). Devuelve
/// el valor confirmado igual que el stepper con `NumberDraft`.
pub fn number_input_stepper_text(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
) -> Option<f32> {
    match number_stepper_core(ui, width, text, value, min, max, step, id_salt, None) {
        StepperOutcome::Pending => None,
        StepperOutcome::Committed(next) => {
            if (next - value).abs() > f32::EPSILON {
                Some(next)
            } else {
                None
            }
        }
    }
}

/// Grupo de eje estilo Bootstrap `.input-group`: celda de etiqueta
/// (`X`/`Y`/`Z`/`W`, ancho [`AXIS_NUMBER_LABEL_WIDTH`]) pegada sin hueco a
/// la izquierda de un [`number_input_stepper_text`], con borde exterior
/// continuo, separador entre celda y campo y la misma altura (26 px) que el
/// campo. Devuelve el valor confirmado (paso ▲/▼ o blur/Enter, clampado).
/// `width` es el ancho total del grupo (celda + texto + columna de botones).
/// `value` es el valor externo vigente contra el que se compara al confirmar.
pub fn axis_number_input(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    color: Color32,
    text: &mut String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
) -> Option<f32> {
    match number_stepper_core(
        ui,
        width,
        text,
        value,
        min,
        max,
        step,
        id_salt,
        Some(AxisPrefix { label, color }),
    ) {
        StepperOutcome::Pending => None,
        StepperOutcome::Committed(next) => {
            if (next - value).abs() > f32::EPSILON {
                Some(next)
            } else {
                None
            }
        }
    }
}

/// Botón selector de color RGBA sin premultiplicar. Devuelve `true` si cambió.
pub fn color_edit_button_rgba(ui: &mut egui::Ui, color: &mut [f32; 4]) -> bool {
    ui.color_edit_button_rgba_unmultiplied(color).changed()
}

/// Icono de acción compacto (filas de escenas). Devuelve `true` si se pulsó.
pub fn icon_action(ui: &mut egui::Ui, icon: &str, size: f32, color: Color32, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let response = icon_action_response(ui, icon, size, color);
    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Como [`icon_action`] pero el glifo se pinta a `glyph_size` en vez de
/// escalar con la caja (`size * 0.78`): la caja clicable sigue siendo
/// `size × size` sin que el icono se vea sobredimensionado frente a un
/// texto de fila más pequeño. Devuelve `true` si se pulsó.
pub fn icon_action_with_glyph_size(
    ui: &mut egui::Ui,
    icon: &str,
    size: f32,
    glyph_size: f32,
    color: Color32,
    hint: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let response = icon_action_paint(ui, icon, size, glyph_size, color);
    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Como [`icon_action`] pero devuelve la respuesta sin tooltip: la vista
/// decide entre `on_hover_text` (habilitado) y `on_disabled_hover_text`
/// (deshabilitado, p. ej. un borrado bloqueado por uso). Sin hint propio.
pub fn icon_action_response(
    ui: &mut egui::Ui,
    icon: &str,
    size: f32,
    color: Color32,
) -> egui::Response {
    icon_action_paint(ui, icon, size, size * 0.78, color)
}

fn icon_action_paint(
    ui: &mut egui::Ui,
    icon: &str,
    size: f32,
    glyph_size: f32,
    color: Color32,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.4 };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(glyph_size),
        color.linear_multiply(alpha),
    );

    response
}

/// Combo de texto. Devuelve `true` si cambió la selección.
pub fn combo_text(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(&'static str, &str)],
    selected: &mut &'static str,
) -> bool {
    let selected_label = options
        .iter()
        .find(|(value, _)| *value == *selected)
        .map(|(_, label)| *label)
        .unwrap_or(*selected);

    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            for (value, label) in options {
                if ui.selectable_label(*value == *selected, *label).clicked() {
                    *selected = *value;
                    changed = true;
                }
            }
        });
    changed
}

/// Combo numérico con etiqueta por valor (p. ej. `0` → «Sin límites»).
pub fn combo_u32_labeled(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(u32, String)],
    selected: &mut u32,
) -> bool {
    let selected_label = options
        .iter()
        .find(|(value, _)| *value == *selected)
        .map(|(_, label)| label.as_str())
        .map_or_else(|| format!("{selected} FPS"), str::to_string);
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            for (value, label) in options {
                if ui.selectable_label(*selected == *value, label).clicked() {
                    *selected = *value;
                    changed = true;
                }
            }
        });
    changed
}

/// Combo con opciones dinámicas `(valor, etiqueta)`. Devuelve `true` si cambió.
pub fn combo_string(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String)],
    selected: &mut Option<String>,
) -> bool {
    combo_string_impl(ui, id, width, options, selected, false)
}

/// Como [`combo_string`], pero el texto seleccionado se muestra en una sola
/// línea truncada al ancho del combo (`ComboBox::truncate`): nunca envuelve
/// ni crece el alto de la fila. Para selects en filas densas de ancho fijo.
pub fn combo_string_truncated(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String)],
    selected: &mut Option<String>,
) -> bool {
    combo_string_impl(ui, id, width, options, selected, true)
}

fn combo_string_impl(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String)],
    selected: &mut Option<String>,
    truncate: bool,
) -> bool {
    let selected_label = selected
        .as_ref()
        .and_then(|value| {
            options
                .iter()
                .find(|(path, _)| path == value)
                .map(|(_, label)| label.clone())
        })
        .unwrap_or_else(|| "—".to_string());

    let mut combo = egui::ComboBox::from_id_salt(id).width(width);
    if truncate {
        combo = combo.truncate();
    }
    let mut changed = false;
    combo.selected_text(selected_label).show_ui(ui, |ui| {
        for (value, label) in options {
            let is_selected = selected.as_deref() == Some(value.as_str());
            if ui.selectable_label(is_selected, label).clicked() {
                *selected = Some(value.clone());
                changed = true;
            }
        }
    });
    changed
}

/// Select de una lista corta ya traducida: muestra el valor actual
/// (`options[*selected]`) y devuelve `true` si la selección cambió.
/// `selected` fuera de rango se corrige a 0; sin opciones no pinta nada.
pub fn select_index(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[String],
    selected: &mut usize,
) -> bool {
    select_index_impl(ui, id, width, options, selected, false)
}

/// Como [`select_index`], pero el texto seleccionado se muestra en una sola
/// línea truncada al ancho del select (`ComboBox::truncate`): nunca envuelve
/// ni crece el alto de la fila. Para selects en filas densas de ancho fijo.
pub fn select_index_truncated(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[String],
    selected: &mut usize,
) -> bool {
    select_index_impl(ui, id, width, options, selected, true)
}

fn select_index_impl(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[String],
    selected: &mut usize,
    truncate: bool,
) -> bool {
    if options.is_empty() {
        return false;
    }
    if *selected >= options.len() {
        *selected = 0;
    }
    let mut combo = egui::ComboBox::from_id_salt(id).width(width);
    if truncate {
        combo = combo.truncate();
    }
    let mut changed = false;
    combo
        .selected_text(options[*selected].clone())
        .show_ui(ui, |ui| {
            for (index, label) in options.iter().enumerate() {
                if ui.selectable_label(index == *selected, label).clicked() {
                    *selected = index;
                    changed = true;
                }
            }
        });
    changed
}

/// Estado de carga de una opción de combo de recursos asíncronos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceState {
    Ready,
    Loading,
    Failed,
}

/// Combo de recursos con estado de carga: los recursos en carga muestran spinner
/// y no se pueden elegir (ni los fallidos), igual que el selector de reemplazo de
/// modelo. Devuelve `true` si cambió la selección.
pub fn combo_resource_string(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(String, String, ResourceState)],
    selected: &mut Option<String>,
) -> bool {
    let selected_label = selected
        .as_ref()
        .and_then(|value| {
            options
                .iter()
                .find(|(path, _, _)| path == value)
                .map(|(_, label, _)| label.clone())
        })
        .unwrap_or_else(|| "—".to_string());

    let mut picked: Option<String> = None;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            for (value, label, state) in options {
                let ready = *state == ResourceState::Ready;
                let is_selected = selected.as_deref() == Some(value.as_str());
                ui.horizontal(|ui| {
                    if *state == ResourceState::Loading {
                        ui.add(egui::Spinner::new().size(12.0));
                    }
                    let row_width = ui.available_width();
                    // Ocupa todo el ancho de la fila: el click funciona en
                    // cualquier punto de la opción, no solo sobre el texto.
                    let response = ui.add_enabled(
                        ready,
                        egui::Button::selectable(is_selected, label.clone())
                            .frame(false)
                            .min_size(egui::vec2(row_width, 0.0)),
                    );
                    if ready && response.clicked() {
                        picked = Some(value.clone());
                    }
                });
            }
        });
    if let Some(path) = picked {
        *selected = Some(path);
        true
    } else {
        false
    }
}

/// Tarjeta de herramienta clicable. Devuelve `true` si se pulsó.
pub fn tool_card_click(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    label: &str,
    color: Color32,
    active: bool,
    hint: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.5 };
    let fill = if active {
        color.linear_multiply(0.22)
    } else if response.hovered() && enabled {
        color.linear_multiply(0.10)
    } else {
        Color32::TRANSPARENT
    };

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill,
        Stroke::new(1.0, color.linear_multiply(alpha)),
        StrokeKind::Inside,
    );

    let center = rect.center();
    painter.text(
        center - egui::vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        top,
        FontId::proportional(9.0),
        color.linear_multiply(alpha),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(20.0),
        color.linear_multiply(alpha),
    );
    painter.text(
        center + egui::vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        bottom,
        FontId::proportional(9.0),
        color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(format!("{label} — {hint}"));
    clicked
}

#[cfg(test)]
mod tests {
    use super::{
        aspect_fit_size, key_hint_spans, split_after_clip_rect, split_badge_text,
        split_fraction_at, split_handle_x, split_image_compare, text_field_margin_y,
    };

    fn assert_size_close(actual: egui::Vec2, expected: egui::Vec2) {
        assert!(
            (actual.x - expected.x).abs() < 0.05 && (actual.y - expected.y).abs() < 0.05,
            "expected {expected:?}, got {actual:?}"
        );
    }

    #[test]
    fn split_fraction_clamps_to_the_rect() {
        let rect = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(300.0, 50.0));
        assert_eq!(split_fraction_at(50.0, rect), 0.0);
        assert_eq!(split_fraction_at(100.0, rect), 0.0);
        assert_eq!(split_fraction_at(200.0, rect), 0.5);
        assert_eq!(split_fraction_at(300.0, rect), 1.0);
        assert_eq!(split_fraction_at(350.0, rect), 1.0);
    }

    #[test]
    fn split_fraction_is_centered_on_degenerate_rects() {
        let zero_width = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(0.0, 50.0));
        assert_eq!(split_fraction_at(10.0, zero_width), 0.5);
        let tiny =
            egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(f32::EPSILON * 0.5, 50.0));
        assert_eq!(split_fraction_at(10.0, tiny), 0.5);
    }

    #[test]
    fn split_handle_x_clamps_the_stored_fraction() {
        let rect = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(300.0, 50.0));
        assert_eq!(split_handle_x(rect, -1.0), 100.0);
        assert_eq!(split_handle_x(rect, 0.0), 100.0);
        assert_eq!(split_handle_x(rect, 0.5), 200.0);
        assert_eq!(split_handle_x(rect, 1.0), 300.0);
        assert_eq!(split_handle_x(rect, 2.0), 300.0);
        assert_eq!(split_handle_x(rect, f32::NAN), 200.0);
    }

    #[test]
    fn split_after_clip_rect_starts_at_the_divider() {
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 10.0), egui::pos2(100.0, 60.0));
        let clip = split_after_clip_rect(rect, 0.5);
        assert_eq!(clip.min, egui::pos2(50.0, 10.0));
        assert_eq!(clip.max, egui::pos2(100.0, 60.0));
        // Out-of-range fractions clamp, so the clip never leaves the rect.
        assert_eq!(split_after_clip_rect(rect, -1.0).min.x, 0.0);
        assert_eq!(split_after_clip_rect(rect, 2.0).min.x, 100.0);
    }

    /// Regression test for the press-to-jump trap: egui's `Sense::click_and_drag`
    /// defers the click-vs-drag decision until the pointer moves past ~6pt or
    /// is released, so a press-and-hold used to leave the divider frozen until
    /// release. The widget must jump on the press frame itself
    /// (`is_pointer_button_down_on`), then keep following the pointer.
    #[test]
    fn split_compare_press_jumps_fraction_immediately() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let before = ctx.load_texture(
            "split_press_test_before",
            egui::ColorImage::filled([400, 100], egui::Color32::RED),
            egui::TextureOptions::LINEAR,
        );
        let after = ctx.load_texture(
            "split_press_test_after",
            egui::ColorImage::filled([400, 100], egui::Color32::BLUE),
            egui::TextureOptions::LINEAR,
        );
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 200.0));

        fn run_frame(
            ctx: &egui::Context,
            before: &egui::TextureHandle,
            after: &egui::TextureHandle,
            fraction: &mut f32,
            screen: egui::Rect,
            rect_out: &mut Option<egui::Rect>,
            time: f64,
            events: Vec<egui::Event>,
        ) -> bool {
            let mut changed = false;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        changed = split_image_compare(
                            ui, before, after, "Before", "After", "400×100", "400×100", fraction,
                            100.0,
                        );
                        *rect_out = Some(ui.min_rect());
                    });
            })
            .drop_without_applying_deltas();
            changed
        }

        fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }
        }

        let mut fraction = 0.5f32;
        let mut rect: Option<egui::Rect> = None;
        // Settle frame: registers the widget rect the press hit-test needs.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.0,
            Vec::new(),
        );
        let laid_out = rect.expect("widget laid out on the settle frame");
        let at = |t: f32| egui::pos2(laid_out.left() + laid_out.width() * t, laid_out.center().y);

        // Press at 25%: the divider must jump THIS frame, not on release.
        let changed = run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.1,
            vec![press(at(0.25), true)],
        );
        assert!(changed, "press frame must report the fraction change");
        assert!(
            (fraction - 0.25).abs() < 0.01,
            "press-and-hold must jump immediately, got fraction {fraction}"
        );

        // Move while held: the divider follows.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.2,
            vec![egui::Event::PointerMoved(at(0.75))],
        );
        assert!(
            (fraction - 0.75).abs() < 0.01,
            "held pointer move must drag the divider, got fraction {fraction}"
        );

        // Hold still (no events): the fraction stays put.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.3,
            Vec::new(),
        );
        assert!(
            (fraction - 0.75).abs() < 0.01,
            "holding still must keep the fraction, got fraction {fraction}"
        );

        // Release at 75%, then a fresh press at 90% jumps on its press frame.
        run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.4,
            vec![press(at(0.75), false)],
        );
        let changed = run_frame(
            &ctx,
            &before,
            &after,
            &mut fraction,
            screen,
            &mut rect,
            0.5,
            vec![press(at(0.9), true)],
        );
        assert!(
            changed,
            "second press frame must report the fraction change"
        );
        assert!(
            (fraction - 0.9).abs() < 0.01,
            "second press must jump immediately, got fraction {fraction}"
        );
    }

    #[test]
    fn aspect_fit_size_preserves_aspect_inside_the_box() {
        // Height-capped square, width-capped landscape, height-capped tall.
        assert_size_close(
            aspect_fit_size(748.0, 440.0, 384, 384),
            egui::vec2(440.0, 440.0),
        );
        assert_size_close(
            aspect_fit_size(748.0, 440.0, 384, 192),
            egui::vec2(748.0, 374.0),
        );
        assert_size_close(
            aspect_fit_size(748.0, 440.0, 192, 384),
            egui::vec2(220.0, 440.0),
        );
    }

    #[test]
    fn aspect_fit_size_is_zero_for_degenerate_inputs() {
        for (width, height, img_w, img_h) in [
            (748.0, 440.0, 0, 384),
            (748.0, 440.0, 384, 0),
            (0.0, 440.0, 384, 384),
            (748.0, 0.0, 384, 384),
            (-10.0, 440.0, 384, 384),
            (748.0, -10.0, 384, 384),
            (f32::NAN, 440.0, 384, 384),
        ] {
            let size = aspect_fit_size(width, height, img_w, img_h);
            assert_eq!(
                size,
                egui::Vec2::ZERO,
                "input {width}x{height} {img_w}x{img_h}"
            );
            assert!(size.x.is_finite() && size.y.is_finite());
        }
    }

    #[test]
    fn split_badge_text_joins_label_and_dims() {
        assert_eq!(
            split_badge_text("Before", "2048×2048"),
            "Before · 2048×2048"
        );
        assert_eq!(split_badge_text("Before", ""), "Before");
        assert_eq!(split_badge_text("", "384×384"), "384×384");
        assert_eq!(split_badge_text("", ""), "");
    }

    #[test]
    fn text_field_margin_y_centers_the_row_at_any_height() {
        // Alto natural (26px de `text_field`): margen ~4, como históricamente.
        assert_eq!(text_field_margin_y(26.0, 17.2), 4);
        // Alto de botón (30px): el aire extra va arriba y abajo por igual.
        assert_eq!(text_field_margin_y(30.0, 17.2), 6);
        // Sin aire extra o con alto menor que la fila: 0, nunca negativo.
        assert_eq!(text_field_margin_y(17.2, 17.2), 0);
        assert_eq!(text_field_margin_y(10.0, 17.2), 0);
        // El alto natural (fila + 2 márgenes) nunca supera el pedido: con
        // 21px de fila a 30px, floor deja 4px y el campo mide 29, no 31.
        assert_eq!(text_field_margin_y(30.0, 21.0), 4);
        for (height, line) in [(26.0, 17.2), (30.0, 21.0), (30.0, 19.9), (44.0, 17.2)] {
            let margin = f32::from(text_field_margin_y(height, line));
            assert!(
                line + 2.0 * margin <= height,
                "natural {line}+2*{margin} must fit height {height}"
            );
        }
    }

    #[test]
    fn key_hint_spans_marks_only_bracketed_keys() {
        assert_eq!(
            key_hint_spans("Clic · [WASD] mover · [C] bajar"),
            vec![
                ("Clic · ".to_owned(), false),
                ("WASD".to_owned(), true),
                (" mover · ".to_owned(), false),
                ("C".to_owned(), true),
                (" bajar".to_owned(), false),
            ]
        );
    }

    #[test]
    fn key_hint_spans_keeps_an_unclosed_bracket_as_text() {
        assert_eq!(
            key_hint_spans("aviso [sin cerrar"),
            vec![
                ("aviso ".to_owned(), false),
                ("[sin cerrar".to_owned(), false),
            ]
        );
    }
}
