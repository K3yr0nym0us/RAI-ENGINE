//! Plantillas HUD editables de cinturón e inventario (placeholders).
//!
//! Solo datos puros sobre los tipos existentes (`PlayerUiButton` y
//! `PlayerUiTextBox`): ningún render nuevo. Los constructores devuelven los
//! elementos ya compuestos con ids consecutivos desde `start_id` (el asignador
//! del motor, `player_ui_text_next_id`) y claves semánticas estables para
//! scripts (`belt_1..=belt_9`, `slot_1..=slot_20`, `inventory_panel`).
//! Las cajas de texto (números del cinturón, título y
//! cantidades del inventario) no tienen clave en el modelo: su identidad es
//! el id y su posición junto al slot que acompañan.

use crate::i18n::TextValue;

use super::config::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiButton, PlayerUiTextBox,
    source_aspect_from_ndc_rect,
};

/// Px de referencia (a 1080p) de un slot del cinturón.
pub const TEMPLATE_SLOT_PX: f32 = 56.0;
/// Hueco entre slots del cinturón, en px de referencia.
pub const TEMPLATE_SLOT_GAP_PX: f32 = 8.0;
/// Slots del cinturón (hotbar clásica).
pub const BELT_SLOT_COUNT: usize = 9;
/// Rejilla del inventario.
pub const INVENTORY_COLUMNS: usize = 5;
pub const INVENTORY_ROWS: usize = 4;
/// Px de referencia (a 1080p) de un slot del inventario (mayor que el del
/// cinturón: constante separada para no agrandar el cinturón de rebote).
pub const INVENTORY_SLOT_PX: f32 = 72.0;
/// Hueco entre slots del inventario, en px de referencia.
pub const INVENTORY_SLOT_GAP_PX: f32 = 12.0;
/// Padding lateral del panel de inventario por lado, en px de referencia
/// (panel = rejilla ocupada + 2× este padding).
pub const INVENTORY_PANEL_PADDING_X_PX: f32 = 24.0;
/// Padding inferior del panel de inventario tras la última fila, en px de
/// referencia. Compacto (40 px): el render aplica `effective_hud_rect`
/// (escala uniforme del layout autorado), así que la contención relativa
/// se conserva a cualquier aspecto y el aire medido en pantalla escala
/// con la escala uniforme sin comerse nunca el borde. (El antiguo 88 px
/// compensaba el sync de solo-alto, ya no usado en render: dejaba el
/// panel excesivamente alto.)
pub const INVENTORY_PANEL_PADDING_BOTTOM_PX: f32 = 40.0;
/// Aire desde el borde superior del panel hasta el título, en px de
/// referencia (cabecera hasta la primera fila: este aire más 32 px de
/// título y 16 px de hueco suman 88 px). Compacto por el mismo motivo que el
/// padding inferior: con la transformación Y coherente de render, el título
/// sigue estrictamente dentro del panel a cualquier aspecto.
const INVENTORY_PANEL_TOP_PX: f32 = 40.0;
/// Altura de la cabecera del inventario (solo el título), en px.
const INVENTORY_HEADER_HEIGHT_PX: f32 = 32.0;
/// Hueco entre la cabecera y la primera fila de la rejilla, en px.
const INVENTORY_HEADER_GAP_PX: f32 = 16.0;
/// Lado del antiguo botón cerrar del inventario, en px de referencia. Solo
/// queda como firma de la plantilla anterior en la reparación del bug
/// isotrópico: la plantilla vigente ya no crea ese botón (el cierre real es
/// TAB/ESC del menú) y el `ensure` de los motores lo elimina de los
/// proyectos existentes.
const INVENTORY_CLOSE_PX: f32 = 32.0;

// Geometría de la plantilla de inventario ANTERIOR (slots de 56 px con gap
// de 8 px y panel de 344×324 px): solo se usa como firma exacta del upgrade
// en `repair_legacy_template_geometry`, nunca para crear elementos nuevos.
const PREVIOUS_INVENTORY_SLOT_PX: f32 = 56.0;
const PREVIOUS_INVENTORY_SLOT_GAP_PX: f32 = 8.0;
const PREVIOUS_INVENTORY_PANEL_PADDING_X_PX: f32 = 16.0;
const PREVIOUS_INVENTORY_PANEL_TOP_PX: f32 = 16.0;
const PREVIOUS_INVENTORY_HEADER_GAP_PX: f32 = 12.0;
const PREVIOUS_INVENTORY_PANEL_PADDING_BOTTOM_PX: f32 = 16.0;

// Aire vertical de la plantilla alta intermedia (panel 456×548 px con
// 88 px arriba/abajo): solo se usa como firma exacta para bajar esos
// paneles ya creados a la altura compacta vigente (456×452 px).
const PREVIOUS_TALL_INVENTORY_PANEL_TOP_PX: f32 = 88.0;
const PREVIOUS_TALL_INVENTORY_PANEL_PADDING_BOTTOM_PX: f32 = 88.0;

/// Fondo de un slot vacío (translúcido para no tapar la escena).
const SLOT_BACKGROUND: [f32; 4] = [0.10, 0.11, 0.14, 0.92];
/// Borde normal de un slot.
const SLOT_BORDER: [f32; 4] = [0.55, 0.60, 0.68, 1.0];
/// Borde/acento del slot seleccionado (el primero del cinturón).
const SLOT_BORDER_SELECTED: [f32; 4] = [1.0, 0.72, 0.25, 1.0];
/// Fondo del panel del inventario (semitransparente, como un menú).
const PANEL_BACKGROUND: [f32; 4] = [0.07, 0.08, 0.11, 0.88];
/// Tinta de los textos de plantilla (números, título, cantidades).
const TEMPLATE_TEXT_COLOR: [f32; 4] = [0.95, 0.96, 0.98, 1.0];

/// Px de referencia 1920×1080 → NDC del eje X (`px·2/1920`).
///
/// La conversión es por eje (como `button_size_ndc_for_text` y el rectado
/// NDC→puntos de los motores): usar la escala del alto (`2/1080`) también
/// para el ancho inflaba cada casilla 1.78× en horizontal y, combinado con
/// el `sync_height_for_viewport` de rebuild/import (que deriva el alto de
/// `width`/`source_aspect`), dejaba los slots con relación ~3.16:1.
fn px_to_ndc_x(px: f32) -> f32 {
    px * 2.0 / HUD_REFERENCE_WIDTH_PX
}

/// Px de referencia 1920×1080 → NDC del eje Y (`px·2/1080`).
fn px_to_ndc_y(px: f32) -> f32 {
    px * 2.0 / HUD_REFERENCE_HEIGHT_PX
}

/// Caja de número (cinturón) / cantidad (inventario) de un slot, en px de
/// referencia 1920×1080 por eje: debe medirse igual que el slot (56×56).
pub const TEMPLATE_LABEL_PX: f32 = 22.0;

fn template_button(
    id: u32,
    key: &str,
    text: &str,
    center_x: f32,
    center_y: f32,
    width_px: f32,
    height_px: f32,
    z_index: i32,
) -> PlayerUiButton {
    PlayerUiButton {
        id,
        key: key.to_string(),
        visible: true,
        script_rhai: String::new(),
        shape_type: "rect".to_string(),
        round: 6.0,
        background_color: SLOT_BACKGROUND,
        texture_path: None,
        transparency_background: 1.0,
        text: TextValue::literal(text),
        text_color: TEMPLATE_TEXT_COLOR,
        transparency_text: 1.0,
        hover_background_color: None,
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: None,
        font_path: String::new(),
        font_name: String::new(),
        font_size: 16.0,
        padding_x: 8.0,
        padding_y: 8.0,
        border_color: SLOT_BORDER,
        border_weight: 1.5,
        center_x,
        center_y,
        width: px_to_ndc_x(width_px),
        height: px_to_ndc_y(height_px),
        // Aspecto emparejado con `ndc_height_for_width` a la referencia
        // 1920×1080 (el mismo cálculo de `fit_to_content`): con el cociente
        // en px (p. ej. 1.0 en un cuadrado), el sync de rebuild/import
        // recalculaba el alto desde el ancho ya convertido y lo aplastaba.
        source_aspect: source_aspect_from_ndc_rect(
            px_to_ndc_x(width_px),
            px_to_ndc_y(height_px),
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

fn template_text(
    id: u32,
    text: &str,
    center_x: f32,
    center_y: f32,
    width_px: f32,
    height_px: f32,
    font_size: f32,
    z_index: i32,
) -> PlayerUiTextBox {
    PlayerUiTextBox {
        id,
        font_path: String::new(),
        font_name: String::new(),
        text: TextValue::literal(text),
        text_color: TEMPLATE_TEXT_COLOR,
        font_size,
        center_x,
        center_y,
        width: px_to_ndc_x(width_px),
        height: px_to_ndc_y(height_px),
        // Aspecto emparejado con `ndc_height_for_width` a la referencia,
        // igual que en `template_button`.
        source_aspect: source_aspect_from_ndc_rect(
            px_to_ndc_x(width_px),
            px_to_ndc_y(height_px),
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

/// Cinturón/hotbar: fila inferior centrada de 9 slots (`belt_1..=belt_9`),
/// cada uno con su número en la esquina superior izquierda. El slot 1 nace
/// con el borde de «seleccionado». El Button ES el slot (marco vacío): una
/// imagen sin textura no dibuja marco en ningún motor, y el elemento Object
/// del HUD es un polígono 2D (no un modelo 3D), así que no hay interior que
/// reutilizar sin pipeline nuevo.
#[must_use]
pub fn belt_hud_elements(start_id: u32) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
    let slot = TEMPLATE_SLOT_PX;
    let step = slot + TEMPLATE_SLOT_GAP_PX;
    let total_px = step * BELT_SLOT_COUNT as f32 - TEMPLATE_SLOT_GAP_PX;
    let center_y = -1.0 + px_to_ndc_y(24.0 + slot * 0.5);
    let first_center_x = -px_to_ndc_x(total_px * 0.5) + px_to_ndc_x(slot * 0.5);

    let mut buttons = Vec::with_capacity(BELT_SLOT_COUNT);
    let mut texts = Vec::with_capacity(BELT_SLOT_COUNT);
    let mut next_id = start_id;
    for index in 0..BELT_SLOT_COUNT {
        let center_x = first_center_x + px_to_ndc_x(step * index as f32);
        let mut button = template_button(
            next_id,
            &format!("belt_{}", index + 1),
            "",
            center_x,
            center_y,
            slot,
            slot,
            0,
        );
        next_id = next_id.saturating_add(1);
        if index == 0 {
            button.border_color = SLOT_BORDER_SELECTED;
            button.border_weight = 3.0;
        }
        buttons.push(button);

        let inset = slot * 0.5 - TEMPLATE_LABEL_PX * 0.5;
        texts.push(template_text(
            next_id,
            &format!("{}", index + 1),
            center_x - px_to_ndc_x(inset),
            center_y + px_to_ndc_y(inset),
            TEMPLATE_LABEL_PX,
            TEMPLATE_LABEL_PX,
            16.0,
            1,
        ));
        next_id = next_id.saturating_add(1);
    }
    (buttons, texts)
}

/// Texto-número asociado a una casilla del cinturón: la plantilla asigna ids
/// entrelazados (botón y su texto en el id siguiente) y el texto literal es
/// el número de casilla. Misma regla que el borrado del grupo en el editor:
/// un texto «1» ajeno (otro id) no pertenece al grupo.
fn belt_number_text<'a>(
    texts: &'a [PlayerUiTextBox],
    button: &PlayerUiButton,
) -> Option<&'a PlayerUiTextBox> {
    let number = template_slot_number(&button.key, "belt_")?;
    texts.iter().find(|text| {
        text.id == button.id.saturating_add(1) && text.text.source_text() == number.to_string()
    })
}

/// Estado del grupo Belt derivado de los elementos existentes (sin struct de
/// grupo persistido): activado cuando TODAS las casillas `belt_*` presentes
/// están visibles y sus textos-número asociados tienen alfa > 0. Mixto ⇒
/// `false`. Sin casillas ⇒ `false`.
#[must_use]
pub fn belt_group_visible(buttons: &[PlayerUiButton], texts: &[PlayerUiTextBox]) -> bool {
    let mut any_slot = false;
    for button in buttons {
        if template_slot_number(&button.key, "belt_").is_none() {
            continue;
        }
        any_slot = true;
        if !button.visible {
            return false;
        }
        if let Some(text) = belt_number_text(texts, button)
            && text.text_color[3] <= 0.0
        {
            return false;
        }
    }
    any_slot
}

/// Pone todo el grupo Belt visible/invisible en una sola operación: las
/// casillas `belt_*` vía su `visible` y los textos-número asociados vía el
/// alfa de su color (1.0 visible / 0.0 invisible; el RGB se conserva).
/// Devuelve `true` si tocó al menos una casilla.
pub fn set_belt_group_visible(
    buttons: &mut [PlayerUiButton],
    texts: &mut [PlayerUiTextBox],
    visible: bool,
) -> bool {
    let alpha = if visible { 1.0 } else { 0.0 };
    let mut touched = false;
    // Recoger primero los ids de texto asociados (borrow de buttons/texts).
    let text_ids: Vec<u32> = buttons
        .iter()
        .filter(|button| template_slot_number(&button.key, "belt_").is_some())
        .filter_map(|button| belt_number_text(texts, button).map(|text| text.id))
        .collect();
    for button in buttons.iter_mut() {
        if template_slot_number(&button.key, "belt_").is_some() {
            button.visible = visible;
            touched = true;
        }
    }
    for text in texts.iter_mut() {
        if text_ids.contains(&text.id) {
            text.text_color[3] = alpha;
        }
    }
    touched
}

/// Inventario: panel central semitransparente con título centrado y una
/// rejilla de 5×4 slots (`slot_1..=slot_20`), cada uno con su caja de
/// cantidad (vacía = sin contar). Sin botón de cerrar ficticio: el cierre
/// real es TAB/ESC del menú. z_index: panel (0) < slots (1) < textos (2).
///
/// El panel se dimensiona desde la rejilla ocupada: el ancho es la rejilla
/// más dos veces `INVENTORY_PANEL_PADDING_X_PX` y el alto es la cabecera
/// (pad superior + título + hueco) + rejilla + el padding inferior
/// declarado. Con las constantes vigentes la rejilla ocupa 408×324 px y
/// el panel 456×452 px, con aire superior e inferior de 40 px (cabecera
/// total de 88 px hasta la primera fila); el título y la última fila
/// siguen dentro tras la transformación Y de render a cualquier aspecto.
#[must_use]
pub fn inventory_hud_elements(start_id: u32) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
    inventory_elements_with_geometry(
        start_id,
        INVENTORY_SLOT_PX,
        INVENTORY_SLOT_GAP_PX,
        INVENTORY_PANEL_PADDING_X_PX,
        INVENTORY_PANEL_TOP_PX,
        INVENTORY_HEADER_GAP_PX,
        INVENTORY_PANEL_PADDING_BOTTOM_PX,
    )
}

/// Plantilla de inventario anterior (56 px, gap 8, panel 344×324): solo
/// sirve como firma exacta para migrar proyectos ya creados. (El antiguo
/// botón cerrar no forma parte de la firma: su geometría nunca afectó a la
/// del resto de elementos y el `ensure` lo elimina por clave.)
fn previous_inventory_hud_elements(start_id: u32) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
    inventory_elements_with_geometry(
        start_id,
        PREVIOUS_INVENTORY_SLOT_PX,
        PREVIOUS_INVENTORY_SLOT_GAP_PX,
        PREVIOUS_INVENTORY_PANEL_PADDING_X_PX,
        PREVIOUS_INVENTORY_PANEL_TOP_PX,
        PREVIOUS_INVENTORY_HEADER_GAP_PX,
        PREVIOUS_INVENTORY_PANEL_PADDING_BOTTOM_PX,
    )
}

/// Estado intermedio de la plantilla (72 px con el panel corto de 456×412 y
/// aires de 16/24 px): firma del inventario ya migrado una vez pero con el
/// panel quedándose corto en pantalla tras el sync por aspecto. Solo sirve
/// como firma exacta para normalizar proyectos ya creados.
fn intermediate_inventory_hud_elements(
    start_id: u32,
) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
    inventory_elements_with_geometry(
        start_id,
        INVENTORY_SLOT_PX,
        INVENTORY_SLOT_GAP_PX,
        INVENTORY_PANEL_PADDING_X_PX,
        16.0,
        INVENTORY_HEADER_GAP_PX,
        24.0,
    )
}

/// Estado alto de la plantilla (72 px con el panel holgado de 456×548 px y
/// aires de 88/88 px): firma del inventario creado con el aire vertical
/// generoso, antes de compactarlo. Solo sirve como firma exacta para
/// normalizar proyectos ya creados a la altura vigente (456×452 px),
/// recolocando título y rejilla desde el panel.
fn tall_inventory_hud_elements(start_id: u32) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
    inventory_elements_with_geometry(
        start_id,
        INVENTORY_SLOT_PX,
        INVENTORY_SLOT_GAP_PX,
        INVENTORY_PANEL_PADDING_X_PX,
        PREVIOUS_TALL_INVENTORY_PANEL_TOP_PX,
        INVENTORY_HEADER_GAP_PX,
        PREVIOUS_TALL_INVENTORY_PANEL_PADDING_BOTTOM_PX,
    )
}

#[allow(clippy::too_many_arguments)]
fn inventory_elements_with_geometry(
    start_id: u32,
    slot: f32,
    gap: f32,
    padding_x: f32,
    top_padding: f32,
    header_gap: f32,
    bottom_padding: f32,
) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
    let step = slot + gap;
    let grid_w_px = step * INVENTORY_COLUMNS as f32 - gap;
    let grid_h_px = step * INVENTORY_ROWS as f32 - gap;
    let panel_w_px = grid_w_px + padding_x * 2.0;
    let panel_h_px =
        top_padding + INVENTORY_HEADER_HEIGHT_PX + header_gap + grid_h_px + bottom_padding;
    let panel_h = px_to_ndc_y(panel_h_px);

    let mut next_id = start_id;
    let mut take_id = || {
        let id = next_id;
        next_id = next_id.saturating_add(1);
        id
    };

    let mut panel = template_button(
        take_id(),
        "inventory_panel",
        "",
        0.0,
        0.0,
        panel_w_px,
        panel_h_px,
        0,
    );
    panel.background_color = PANEL_BACKGROUND;
    panel.round = 8.0;

    // Cabecera: título centrado dentro de la franja
    // `top_padding + INVENTORY_HEADER_HEIGHT_PX` (sin solapar la primera
    // fila: entre cabecera y rejilla va el hueco).
    let title = template_text(
        take_id(),
        "Inventory",
        0.0,
        panel_h * 0.5 - px_to_ndc_y(top_padding + INVENTORY_HEADER_HEIGHT_PX * 0.5),
        240.0,
        INVENTORY_HEADER_HEIGHT_PX,
        24.0,
        2,
    );

    let grid_top =
        panel_h * 0.5 - px_to_ndc_y(top_padding + INVENTORY_HEADER_HEIGHT_PX + header_gap);
    let first_slot_x = -px_to_ndc_x(grid_w_px * 0.5) + px_to_ndc_x(slot * 0.5);
    let mut buttons = vec![panel];
    let mut texts = vec![title];
    buttons.reserve(INVENTORY_COLUMNS * INVENTORY_ROWS);
    texts.reserve(INVENTORY_COLUMNS * INVENTORY_ROWS);
    for row in 0..INVENTORY_ROWS {
        let center_y = grid_top - px_to_ndc_y(slot * 0.5) - px_to_ndc_y(step * row as f32);
        for col in 0..INVENTORY_COLUMNS {
            let number = row * INVENTORY_COLUMNS + col + 1;
            let center_x = first_slot_x + px_to_ndc_x(step * col as f32);
            buttons.push(template_button(
                take_id(),
                &format!("slot_{number}"),
                "",
                center_x,
                center_y,
                slot,
                slot,
                1,
            ));
            texts.push(template_text(
                take_id(),
                "",
                center_x + px_to_ndc_x(slot * 0.5 - TEMPLATE_LABEL_PX * 0.5),
                center_y - px_to_ndc_y(slot * 0.5 - TEMPLATE_LABEL_PX * 0.5),
                TEMPLATE_LABEL_PX,
                TEMPLATE_LABEL_PX,
                15.0,
                2,
            ));
        }
    }
    (buttons, texts)
}

/// Elementos de la plantilla pedida (`"belt"` | `"inventory"`), o `None` si
/// el nombre no existe.
#[must_use]
pub fn template_elements(
    kind: &str,
    start_id: u32,
) -> Option<(Vec<PlayerUiButton>, Vec<PlayerUiTextBox>)> {
    match kind {
        "belt" => Some(belt_hud_elements(start_id)),
        "inventory" => Some(inventory_hud_elements(start_id)),
        _ => None,
    }
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-3
}

/// Número de una clave de slot de plantilla (`belt_1..` / `slot_1..`), si lo es.
fn template_slot_number(key: &str, prefix: &str) -> Option<usize> {
    key.strip_prefix(prefix)
        .and_then(|suffix| suffix.parse::<usize>().ok())
}

/// Firma del bug anterior: ancho NDC isotrópico (`px·2/1080` también en X) y
/// `source_aspect` guardado en cociente de px en vez del emparejado con
/// `ndc_height_for_width`. El alto guardado no forma parte de la firma: el
/// sync de rebuild/import ya pudo recalcularlo según el viewport.
fn is_legacy_template_button(button: &PlayerUiButton, width_px: f32, height_px: f32) -> bool {
    approx_eq(button.width, px_to_ndc_y(width_px))
        && approx_eq(button.source_aspect, width_px / height_px.max(0.01))
}

fn copy_button_geometry(dst: &mut PlayerUiButton, src: &PlayerUiButton) -> bool {
    let changed = dst.center_x != src.center_x
        || dst.center_y != src.center_y
        || dst.width != src.width
        || dst.height != src.height
        || dst.source_aspect != src.source_aspect;
    dst.center_x = src.center_x;
    dst.center_y = src.center_y;
    dst.width = src.width;
    dst.height = src.height;
    dst.source_aspect = src.source_aspect;
    changed
}

fn copy_text_geometry(dst: &mut PlayerUiTextBox, src: &PlayerUiTextBox) -> bool {
    let changed = dst.center_x != src.center_x
        || dst.center_y != src.center_y
        || dst.width != src.width
        || dst.height != src.height
        || dst.source_aspect != src.source_aspect;
    dst.center_x = src.center_x;
    dst.center_y = src.center_y;
    dst.width = src.width;
    dst.height = src.height;
    dst.source_aspect = src.source_aspect;
    changed
}

/// Firma exacta de la plantilla de inventario anterior (56 px, gap 8, panel
/// 344×324): centro, ancho y `source_aspect` emparejado iguales a la plantilla
/// anterior. El alto guardado queda fuera, como en la firma del bug isotrópico:
/// el sync de rebuild/import puede haberlo recalculado según el viewport. Una
/// casilla recolocada o redimensionada a mano no empareja y queda intacta.
fn button_matches_previous_geometry(button: &PlayerUiButton, previous: &PlayerUiButton) -> bool {
    // Saves written before the physical-aspect fix stored the aspect paired
    // with the old `ndc_height_for_width` form at the reference viewport:
    // `R * (1080 / 1920)^2`. Accept either stored form so the signature
    // still migrates those projects to the current template geometry.
    let legacy_aspect =
        previous.source_aspect * (HUD_REFERENCE_HEIGHT_PX / HUD_REFERENCE_WIDTH_PX).powi(2);
    approx_eq(button.center_x, previous.center_x)
        && approx_eq(button.center_y, previous.center_y)
        && approx_eq(button.width, previous.width)
        && (approx_eq(button.source_aspect, previous.source_aspect)
            || approx_eq(button.source_aspect, legacy_aspect))
}

fn text_matches_previous_geometry(text: &PlayerUiTextBox, previous: &PlayerUiTextBox) -> bool {
    // Height stays out of the signature: the rebuild sync now derives it
    // from width + aspect at the current viewport, so a saved box may
    // legitimately carry a synced height different from the template's.
    approx_eq(text.center_x, previous.center_x)
        && approx_eq(text.center_y, previous.center_y)
        && approx_eq(text.width, previous.width)
        && approx_eq(text.source_aspect, previous.source_aspect)
}

/// Repara en sitio la geometría de las casillas de plantilla guardadas con
/// la conversión isotrópica anterior (ancho inflado + `source_aspect` en
/// cociente de px, que el sync de rebuild/import convertía en alto
/// aplastado al guardar). Solo actúa si algún slot/panel/cerrar presenta
/// la firma exacta del bug; una casilla redimensionada o recolocada a mano
/// (ancho/aspecto distintos) queda intacta. Al emparejar, restaura centro,
/// tamaño y aspecto desde la plantilla vigente, conservando ids, claves y
/// el resto de campos editables. Las cajas asociadas (nº del cinturón,
/// título y cantidades del inventario) se localizan por el invariante de
/// la plantilla —su id es `slot.id + 1`— y también se reparan; sin pareja
/// se repara solo el botón. Devuelve si cambió algo; es idempotente (tras
/// reparar la firma desaparece).
///
/// Además normaliza la plantilla de inventario anterior a la geometría
/// vigente (72 px, gap 12, panel compacto de 456×452 px), desde cualquiera
/// de sus estados guardados: la anterior ya corregida (56 px, panel
/// 344×324), la intermedia (72 px con el panel corto de 456×412) y la alta
/// (72 px con el panel holgado de 456×548 y aires de 88 px). Solo se
/// recoloca/redimensiona lo que empareja exactamente con una de esas firmas
/// (ver `button_matches_previous_geometry`); una casilla recolocada o
/// redimensionada a mano fuera de ellas queda intacta, igual que su caja de
/// cantidad. El panel además se normaliza cuando la plantilla está detectada
/// por sus casillas y el panel sigue centrado con uno de los anchos de
/// plantilla (344 o 456 px), aunque su `source_aspect` guardado ya no
/// empareje (p. ej. recalculado en otra sesión): sin esa guarda, un panel
/// corto dejaba el título y la última fila fuera tras migrar el resto. Ids,
/// claves y campos no geométricos se conservan. El antiguo botón
/// `inventory_close` no se copia aquí: lo elimina el `ensure` del motor con
/// `remove_inventory_close_button`.
pub fn repair_legacy_template_geometry(
    buttons: &mut [PlayerUiButton],
    texts: &mut [PlayerUiTextBox],
) -> bool {
    let mut changed = false;

    let belt_legacy = buttons.iter().any(|button| {
        template_slot_number(&button.key, "belt_")
            .is_some_and(|number| (1..=BELT_SLOT_COUNT).contains(&number))
            && is_legacy_template_button(button, TEMPLATE_SLOT_PX, TEMPLATE_SLOT_PX)
    });
    if belt_legacy {
        let (expected_buttons, expected_texts) = belt_hud_elements(1);
        for button in buttons.iter_mut() {
            let Some(number) = template_slot_number(&button.key, "belt_") else {
                continue;
            };
            if !(1..=BELT_SLOT_COUNT).contains(&number) {
                continue;
            }
            changed |= copy_button_geometry(button, &expected_buttons[number - 1]);
            if let Some(text) = texts
                .iter_mut()
                .find(|text| text.id == button.id.saturating_add(1))
            {
                changed |= copy_text_geometry(text, &expected_texts[number - 1]);
            }
        }
    }

    let previous_step = PREVIOUS_INVENTORY_SLOT_PX + PREVIOUS_INVENTORY_SLOT_GAP_PX;
    let panel_w_px = previous_step * INVENTORY_COLUMNS as f32 - PREVIOUS_INVENTORY_SLOT_GAP_PX
        + PREVIOUS_INVENTORY_PANEL_PADDING_X_PX * 2.0;
    let panel_h_px = PREVIOUS_INVENTORY_PANEL_TOP_PX
        + INVENTORY_HEADER_HEIGHT_PX
        + PREVIOUS_INVENTORY_HEADER_GAP_PX
        + (previous_step * INVENTORY_ROWS as f32 - PREVIOUS_INVENTORY_SLOT_GAP_PX)
        + PREVIOUS_INVENTORY_PANEL_PADDING_BOTTOM_PX;
    let inventory_legacy = buttons.iter().any(|button| {
        let slot_number = template_slot_number(&button.key, "slot_");
        (slot_number
            .is_some_and(|number| (1..=INVENTORY_COLUMNS * INVENTORY_ROWS).contains(&number))
            && is_legacy_template_button(
                button,
                PREVIOUS_INVENTORY_SLOT_PX,
                PREVIOUS_INVENTORY_SLOT_PX,
            ))
            || (button.key == "inventory_panel"
                && is_legacy_template_button(button, panel_w_px, panel_h_px))
            || (button.key == "inventory_close"
                && is_legacy_template_button(button, INVENTORY_CLOSE_PX, INVENTORY_CLOSE_PX))
    });
    if inventory_legacy {
        let (expected_buttons, expected_texts) = inventory_hud_elements(1);
        let panel_id = buttons
            .iter()
            .find(|button| button.key == "inventory_panel")
            .map(|button| button.id);
        for button in buttons.iter_mut() {
            let slot_number = template_slot_number(&button.key, "slot_");
            let is_template_button = button.key == "inventory_panel"
                || button.key == "inventory_close"
                || slot_number.is_some_and(|number| {
                    (1..=INVENTORY_COLUMNS * INVENTORY_ROWS).contains(&number)
                });
            if !is_template_button {
                continue;
            }
            let Some(expected) = expected_buttons.iter().find(|e| e.key == button.key) else {
                continue;
            };
            changed |= copy_button_geometry(button, expected);
            if let Some(number) = slot_number
                && let Some(text) = texts
                    .iter_mut()
                    .find(|text| text.id == button.id.saturating_add(1))
            {
                // `expected_texts[0]` es el título; la cantidad de `slot_n`
                // está en la posición `n`.
                changed |= copy_text_geometry(text, &expected_texts[number]);
            }
        }
        if let Some(panel_id) = panel_id
            && let Some(title) = texts
                .iter_mut()
                .find(|text| text.id == panel_id.saturating_add(1))
        {
            changed |= copy_text_geometry(title, &expected_texts[0]);
        }
    }

    // Normalización de la plantilla de inventario anterior: migra solo los
    // elementos que emparejan exactamente con la plantilla de 56 px, con la
    // intermedia de 72 px/panel corto o con la alta de 72 px/panel 456×548;
    // los retoques manuales (fuera de esas firmas) y sus cantidades
    // asociadas quedan intactos.
    let signatures = [
        previous_inventory_hud_elements(1),
        intermediate_inventory_hud_elements(1),
        tall_inventory_hud_elements(1),
    ];
    let (expected_buttons, expected_texts) = inventory_hud_elements(1);
    let button_matches_signature = |button: &PlayerUiButton| {
        signatures.iter().any(|(sig_buttons, _sig_texts)| {
            sig_buttons
                .iter()
                .find(|e| e.key == button.key)
                .is_some_and(|e| button_matches_previous_geometry(button, e))
        })
    };
    let template_detected = buttons.iter().any(&button_matches_signature);
    // Anchos de panel de las plantillas firmadas (344 y 456 px), para la
    // guarda de normalización del panel centrado con aspecto ya no emparejado.
    let signature_panel_widths: Vec<f32> = signatures
        .iter()
        .filter_map(|(sig_buttons, _)| {
            sig_buttons
                .iter()
                .find(|e| e.key == "inventory_panel")
                .map(|e| e.width)
        })
        .collect();
    let mut panel_upgraded = false;
    let mut upgraded_panel_id = None;
    for button in buttons.iter_mut() {
        if button.key == "inventory_close" {
            // Sin copia: la plantilla vigente no lo crea y el `ensure` del
            // motor lo elimina de la lista (ver `remove_inventory_close_button`).
            continue;
        }
        let slot_number = template_slot_number(&button.key, "slot_");
        let is_template_button = button.key == "inventory_panel"
            || slot_number
                .is_some_and(|number| (1..=INVENTORY_COLUMNS * INVENTORY_ROWS).contains(&number));
        if !is_template_button {
            continue;
        }
        let matched = button_matches_signature(button);
        let panel_fallback = button.key == "inventory_panel"
            && template_detected
            && approx_eq(button.center_x, 0.0)
            && approx_eq(button.center_y, 0.0)
            && signature_panel_widths
                .iter()
                .any(|width| approx_eq(button.width, *width));
        if !matched && !panel_fallback {
            continue;
        }
        let Some(expected) = expected_buttons.iter().find(|e| e.key == button.key) else {
            continue;
        };
        if button.key == "inventory_panel" {
            panel_upgraded = true;
            upgraded_panel_id = Some(button.id);
        }
        changed |= copy_button_geometry(button, expected);
        if let Some(number) = slot_number
            && let Some(text) = texts
                .iter_mut()
                .find(|text| text.id == button.id.saturating_add(1))
            && signatures.iter().any(|(_sig_buttons, sig_texts)| {
                text_matches_previous_geometry(text, &sig_texts[number])
            })
        {
            changed |= copy_text_geometry(text, &expected_texts[number]);
        }
    }
    if panel_upgraded
        && let Some(panel_id) = upgraded_panel_id
        && let Some(title) = texts
            .iter_mut()
            .find(|text| text.id == panel_id.saturating_add(1))
        && signatures
            .iter()
            .any(|(_sig_buttons, sig_texts)| text_matches_previous_geometry(title, &sig_texts[0]))
    {
        changed |= copy_text_geometry(title, &expected_texts[0]);
    }

    changed
}

/// Elimina el antiguo botón ficticio `inventory_close` de una lista de
/// botones del inventario (el cierre real es TAB/ESC del menú). Lo invoca el
/// `ensure` de la pantalla Inventory de cada motor antes de reparar la
/// geometría; es idempotente y no toca ningún otro elemento. Devuelve si
/// eliminó algo.
pub fn remove_inventory_close_button(buttons: &mut Vec<PlayerUiButton>) -> bool {
    let before = buttons.len();
    buttons.retain(|button| button.key != "inventory_close");
    buttons.len() != before
}

/// Genera en el motor el alta de plantillas HUD (`add_player_ui_template`).
///
/// Inserción atómica en el contexto de edición activo: un solo paso de undo,
/// ids del asignador global del motor (`player_ui_text_next_id`) y el resumen
/// de lista habitual para que el editor vea los elementos al momento. Los
/// comandos de alta sueltos no sirven aquí: no aceptan geometría (posición/
/// tamaño) y asignan el id en el motor, así que el editor no podría colocar
/// ni referenciar los elementos compuestos.
#[macro_export]
macro_rules! player_ui_templates_impl {
    ($state:ty $(,)?) => {
        impl $state {
            pub(crate) fn add_player_ui_template(&mut self, kind: &str) -> Result<(), String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;
                let start_id = self.player_ui_text_next_id;
                let (buttons, texts) =
                    rai_engine_core::player_ui::template_elements(kind, start_id)
                        .ok_or_else(|| format!("plantilla de HUD desconocida: {kind}"))?;
                let count = buttons.len() + texts.len();
                if count == 0 {
                    return Err(format!("plantilla de HUD vacía: {kind}"));
                }

                self.push_undo_player_ui_hud();
                self.player_ui_text_next_id = start_id.saturating_add(count as u32);
                self.player_ui_buttons
                    .entry(key.clone())
                    .or_default()
                    .extend(buttons);
                self.player_ui_text_boxes
                    .entry(key)
                    .or_default()
                    .extend(texts);
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                log::info!("[player-ui] plantilla «{kind}» añadida: {count} elementos");
                Ok(())
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn all_ids(buttons: &[PlayerUiButton], texts: &[PlayerUiTextBox]) -> Vec<u32> {
        buttons
            .iter()
            .map(|b| b.id)
            .chain(texts.iter().map(|t| t.id))
            .collect()
    }

    fn assert_consecutive_unique(ids: &[u32], start_id: u32) {
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        let expected: Vec<u32> = (0..ids.len() as u32).map(|i| start_id + i).collect();
        assert_eq!(sorted, expected);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    }

    fn assert_editable(buttons: &[PlayerUiButton], texts: &[PlayerUiTextBox]) {
        assert!(buttons.iter().all(|b| !b.locked && b.visible));
        assert!(texts.iter().all(|t| !t.locked));
    }

    fn distinct_sorted(values: &[f32]) -> Vec<f32> {
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        sorted.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        sorted
    }

    #[test]
    fn belt_has_nine_unique_stable_keys_and_consecutive_ids() {
        let (buttons, texts) = belt_hud_elements(100);
        assert_eq!(buttons.len(), BELT_SLOT_COUNT);
        assert_eq!(texts.len(), BELT_SLOT_COUNT);
        let keys: Vec<&str> = buttons.iter().map(|b| b.key.as_str()).collect();
        let expected: Vec<String> = (1..=BELT_SLOT_COUNT).map(|i| format!("belt_{i}")).collect();
        assert_eq!(
            keys,
            expected.iter().map(String::as_str).collect::<Vec<_>>()
        );
        assert_consecutive_unique(&all_ids(&buttons, &texts), 100);
        assert_editable(&buttons, &texts);
    }

    #[test]
    fn belt_slots_form_a_single_bottom_row_inside_ndc() {
        let (buttons, _texts) = belt_hud_elements(1);
        let center_ys = distinct_sorted(&buttons.iter().map(|b| b.center_y).collect::<Vec<_>>());
        assert_eq!(center_ys.len(), 1, "el cinturón es una sola fila");
        let mut ordered: Vec<&PlayerUiButton> = buttons.iter().collect();
        ordered.sort_by(|a, b| a.center_x.total_cmp(&b.center_x));
        for pair in ordered.windows(2) {
            assert!(pair[0].center_x < pair[1].center_x);
        }
        for button in &buttons {
            assert!(button.center_x - button.width * 0.5 >= -1.0);
            assert!(button.center_x + button.width * 0.5 <= 1.0);
            assert!(button.center_y - button.height * 0.5 >= -1.0);
            assert!(button.center_y + button.height * 0.5 <= 1.0);
        }
        let first = &buttons[0];
        let bottom_margin = (first.center_y - first.height * 0.5) - (-1.0);
        assert!((bottom_margin - px_to_ndc_y(24.0)).abs() < 1e-6);
        // El número de cada slot cuelga de su esquina superior izquierda.
        let (_buttons, texts) = belt_hud_elements(1);
        for (index, text) in texts.iter().enumerate() {
            assert_eq!(text.text.source_text(), format!("{}", index + 1).as_str());
            let slot = &buttons[index];
            assert!(text.center_x < slot.center_x);
            assert!(text.center_y > slot.center_y);
        }
    }

    #[test]
    fn belt_group_visibility_derives_from_slots_and_numbers() {
        let (mut buttons, mut texts) = belt_hud_elements(100);
        // Recién creado: todo visible ⇒ grupo activado.
        assert!(belt_group_visible(&buttons, &texts));

        // Ocultar el grupo entero: casillas invisibles y números con alfa 0.
        assert!(set_belt_group_visible(&mut buttons, &mut texts, false));
        assert!(buttons.iter().all(|b| !b.visible));
        assert!(texts.iter().all(|t| t.text_color[3] == 0.0));
        assert!(!belt_group_visible(&buttons, &texts));

        // Mixto (una casilla visible): el grupo se lee apagado.
        buttons[0].visible = true;
        assert!(!belt_group_visible(&buttons, &texts));

        // Reactivar pone todo visible en una sola operación.
        assert!(set_belt_group_visible(&mut buttons, &mut texts, true));
        assert!(belt_group_visible(&buttons, &texts));
        assert!(texts.iter().all(|t| t.text_color[3] == 1.0));
    }

    #[test]
    fn inventory_grid_is_5x4_inside_the_panel_with_ordered_z() {
        let (buttons, texts) = inventory_hud_elements(500);
        assert_consecutive_unique(&all_ids(&buttons, &texts), 500);
        assert_editable(&buttons, &texts);

        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        // Sin botón de cerrar ficticio: el cierre real es TAB/ESC del menú.
        assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
        assert_eq!(buttons.len(), 1 + INVENTORY_COLUMNS * INVENTORY_ROWS);
        assert_eq!(texts.len(), 1 + INVENTORY_COLUMNS * INVENTORY_ROWS);
        assert_eq!(panel.z_index, 0);

        let slots: Vec<&PlayerUiButton> = buttons
            .iter()
            .filter(|b| b.key.starts_with("slot_"))
            .collect();
        assert_eq!(slots.len(), INVENTORY_COLUMNS * INVENTORY_ROWS);
        let slot_keys: HashSet<&str> = slots.iter().map(|b| b.key.as_str()).collect();
        assert_eq!(slot_keys.len(), slots.len());
        for number in 1..=(INVENTORY_COLUMNS * INVENTORY_ROWS) {
            assert!(slot_keys.contains(format!("slot_{number}").as_str()));
        }
        assert_eq!(
            distinct_sorted(&slots.iter().map(|b| b.center_x).collect::<Vec<_>>()).len(),
            INVENTORY_COLUMNS
        );
        assert_eq!(
            distinct_sorted(&slots.iter().map(|b| b.center_y).collect::<Vec<_>>()).len(),
            INVENTORY_ROWS
        );

        let (px0, py0) = (
            panel.center_x - panel.width * 0.5,
            panel.center_y - panel.height * 0.5,
        );
        let (px1, py1) = (
            panel.center_x + panel.width * 0.5,
            panel.center_y + panel.height * 0.5,
        );
        for slot in &slots {
            assert_eq!(slot.z_index, 1);
            assert!(slot.center_x - slot.width * 0.5 >= px0);
            assert!(slot.center_x + slot.width * 0.5 <= px1);
            assert!(slot.center_y - slot.height * 0.5 >= py0);
            assert!(slot.center_y + slot.height * 0.5 <= py1);
        }
        // Título y cantidades por encima de los slots, dentro del panel.
        assert!(texts.iter().all(|t| t.z_index == 2));
        let title = &texts[0];
        assert!(title.center_x - title.width * 0.5 >= px0);
        assert!(title.center_x + title.width * 0.5 <= px1);
        assert!(title.center_y - title.height * 0.5 >= py0);
        assert!(title.center_y + title.height * 0.5 <= py1);
        assert_eq!(texts[0].text.source_text(), "Inventory");
        assert!(texts[1..].iter().all(|t| t.text.source_text() == ""));
    }

    fn width_px(button: &PlayerUiButton) -> f32 {
        button.width * HUD_REFERENCE_WIDTH_PX * 0.5
    }

    fn height_px(button: &PlayerUiButton) -> f32 {
        button.height * HUD_REFERENCE_HEIGHT_PX * 0.5
    }

    fn assert_slot_square_px(button: &PlayerUiButton, expected_px: f32) {
        assert!(
            (width_px(button) - expected_px).abs() < 1e-4,
            "{}: ancho {} px",
            button.key,
            width_px(button)
        );
        assert!(
            (height_px(button) - expected_px).abs() < 1e-4,
            "{}: alto {} px",
            button.key,
            height_px(button)
        );
        // El aspecto guardado debe ser el emparejado con
        // `ndc_height_for_width` a la referencia (no el cociente en px).
        let expected_aspect = source_aspect_from_ndc_rect(
            button.width,
            button.height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        );
        assert!(
            (button.source_aspect - expected_aspect).abs() < 1e-6,
            "{}: source_aspect {} != {expected_aspect}",
            button.key,
            button.source_aspect
        );
    }

    fn assert_label_inside_slot(text: &PlayerUiTextBox, slot: &PlayerUiButton, what: &str) {
        assert!(
            (text.width * HUD_REFERENCE_WIDTH_PX * 0.5 - TEMPLATE_LABEL_PX).abs() < 1e-4,
            "{what}: ancho de etiqueta {} px",
            text.width * HUD_REFERENCE_WIDTH_PX * 0.5
        );
        assert!(
            (text.height * HUD_REFERENCE_HEIGHT_PX * 0.5 - TEMPLATE_LABEL_PX).abs() < 1e-4,
            "{what}: alto de etiqueta {} px",
            text.height * HUD_REFERENCE_HEIGHT_PX * 0.5
        );
        let eps = 1e-6;
        assert!(
            text.center_x - text.width * 0.5 >= slot.center_x - slot.width * 0.5 - eps,
            "{what}"
        );
        assert!(
            text.center_x + text.width * 0.5 <= slot.center_x + slot.width * 0.5 + eps,
            "{what}"
        );
        assert!(
            text.center_y - text.height * 0.5 >= slot.center_y - slot.height * 0.5 - eps,
            "{what}"
        );
        assert!(
            text.center_y + text.height * 0.5 <= slot.center_y + slot.height * 0.5 + eps,
            "{what}"
        );
    }

    #[test]
    fn belt_slots_measure_56px_and_inventory_slots_72px_square_and_survive_viewport_sync() {
        let (belt, _belt_texts) = belt_hud_elements(1);
        let (inventory, inv_texts) = inventory_hud_elements(500);
        let inventory_slots: Vec<&PlayerUiButton> = inventory
            .iter()
            .filter(|b| b.key.starts_with("slot_"))
            .collect();
        assert_eq!(inventory_slots.len(), INVENTORY_COLUMNS * INVENTORY_ROWS);

        // El cinturón conserva sus 56 px cuadrados (no se agranda de rebote).
        for slot in &belt {
            assert_slot_square_px(slot, TEMPLATE_SLOT_PX);
        }
        let mut belt_centers: Vec<f32> = belt.iter().map(|b| b.center_x).collect();
        belt_centers.sort_by(|a, b| a.total_cmp(b));
        for pair in belt_centers.windows(2) {
            let gap_px = ((pair[1] - pair[0]) - belt[0].width) * HUD_REFERENCE_WIDTH_PX * 0.5;
            assert!(
                (gap_px - TEMPLATE_SLOT_GAP_PX).abs() < 1e-3,
                "hueco del cinturón {gap_px} px"
            );
        }

        // El inventario usa slots de 72 px cuadrados con gap de 12 px medido
        // por centros, y sobreviven al sync de viewport a la referencia.
        for slot in &inventory_slots {
            assert_slot_square_px(slot, INVENTORY_SLOT_PX);
            let mut synced = (*slot).clone();
            let height_before = synced.height;
            synced.sync_height_for_viewport(HUD_REFERENCE_WIDTH_PX, HUD_REFERENCE_HEIGHT_PX);
            assert!(
                (synced.height - height_before).abs() < 1e-6,
                "{}: sync cambió el alto {height_before} -> {}",
                slot.key,
                synced.height
            );
            assert_slot_square_px(&synced, INVENTORY_SLOT_PX);
        }
        let mut column_centers = distinct_sorted(
            &inventory_slots
                .iter()
                .map(|b| b.center_x)
                .collect::<Vec<_>>(),
        );
        column_centers.sort_by(|a, b| a.total_cmp(b));
        for pair in column_centers.windows(2) {
            let gap_px =
                ((pair[1] - pair[0]) - inventory_slots[0].width) * HUD_REFERENCE_WIDTH_PX * 0.5;
            assert!(
                (gap_px - INVENTORY_SLOT_GAP_PX).abs() < 1e-3,
                "hueco del inventario {gap_px} px"
            );
        }

        // Panel compacto calculado desde la rejilla: rejilla 408×324 px,
        // panel 456×452 px (padding lateral 24 px/lado, aire superior de
        // 40 px hasta el título, cabecera de 88 px desde el borde superior
        // a la primera fila y padding inferior de 40 px tras la última
        // fila; la transformación Y de render escala centros y altos a la
        // vez, así que ese aire se conserva a cualquier aspecto).
        let panel = inventory
            .iter()
            .find(|b| b.key == "inventory_panel")
            .unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
        assert!((height_px(panel) - 452.0).abs() < 1e-4);
        let (px0, py0) = (
            panel.center_x - panel.width * 0.5,
            panel.center_y - panel.height * 0.5,
        );
        let (px1, py1) = (
            panel.center_x + panel.width * 0.5,
            panel.center_y + panel.height * 0.5,
        );
        let grid_min_x = inventory_slots
            .iter()
            .map(|s| s.center_x - s.width * 0.5)
            .fold(f32::INFINITY, f32::min);
        let grid_max_x = inventory_slots
            .iter()
            .map(|s| s.center_x + s.width * 0.5)
            .fold(f32::NEG_INFINITY, f32::max);
        let grid_min_y = inventory_slots
            .iter()
            .map(|s| s.center_y - s.height * 0.5)
            .fold(f32::INFINITY, f32::min);
        let grid_max_y = inventory_slots
            .iter()
            .map(|s| s.center_y + s.height * 0.5)
            .fold(f32::NEG_INFINITY, f32::max);
        let to_px_x = |ndc: f32| ndc * HUD_REFERENCE_WIDTH_PX * 0.5;
        let to_px_y = |ndc: f32| ndc * HUD_REFERENCE_HEIGHT_PX * 0.5;
        assert!(
            (to_px_x(grid_min_x - px0) - INVENTORY_PANEL_PADDING_X_PX).abs() < 1e-3,
            "padding izquierdo {} px",
            to_px_x(grid_min_x - px0)
        );
        assert!(
            (to_px_x(px1 - grid_max_x) - INVENTORY_PANEL_PADDING_X_PX).abs() < 1e-3,
            "padding derecho {} px",
            to_px_x(px1 - grid_max_x)
        );
        assert!(
            (to_px_y(grid_min_y - py0) - INVENTORY_PANEL_PADDING_BOTTOM_PX).abs() < 1e-3,
            "padding inferior {} px",
            to_px_y(grid_min_y - py0)
        );
        // Cabecera libre: del borde superior del panel a la primera fila hay
        // 88 px (40 de aire superior + 32 de título + 16 de hueco) y el
        // título no solapa la primera fila.
        let header_px = to_px_y(py1 - grid_max_y);
        assert!((header_px - 88.0).abs() < 1e-3, "cabecera {header_px} px");
        assert!(to_px_x(grid_min_x - px0) >= 16.0);
        assert!(to_px_x(px1 - grid_max_x) >= 16.0);
        assert!(to_px_y(grid_min_y - py0) >= 16.0);
        let title = &inv_texts[0];
        assert!(title.center_y - title.height * 0.5 >= grid_max_y);
        // Aire superior entre el borde del panel y el del título: 40 px.
        let title_air_px = to_px_y(py1 - (title.center_y + title.height * 0.5));
        assert!(
            (title_air_px - INVENTORY_PANEL_TOP_PX).abs() < 1e-3,
            "aire superior del título {title_air_px} px"
        );
    }

    #[test]
    fn labels_measure_22px_and_stay_inside_their_slot() {
        let (belt, belt_texts) = belt_hud_elements(1);
        for (slot, text) in belt.iter().zip(&belt_texts) {
            assert_label_inside_slot(text, slot, &slot.key);
        }
        let (inventory, inv_texts) = inventory_hud_elements(500);
        // texts[0] es el título; la cantidad de slot_n está en texts[n].
        for (number, text) in inv_texts.iter().enumerate().skip(1) {
            let slot = inventory
                .iter()
                .find(|b| b.key == format!("slot_{number}"))
                .unwrap();
            assert_label_inside_slot(text, slot, &slot.key);
        }
    }

    #[test]
    fn empty_slots_keep_height_through_props_guard_and_import_sync() {
        // Roundtrip construcción → props → import para un slot vacío: en
        // `hud_props` el ajuste al contenido se salta cuando el texto
        // resuelto está vacío, y la única mutación restante al importar/
        // reconstruir es `sync_height_for_viewport`, que con el aspecto
        // emparejado a la referencia no toca el alto explícito (56 px).
        let (mut belt, _texts) = belt_hud_elements(1);
        let (mut inventory, _inv_texts) = inventory_hud_elements(500);
        for button in belt.iter_mut().chain(inventory.iter_mut()) {
            assert!(
                button.text.source_text().trim().is_empty(),
                "{} debería nacer con texto vacío",
                button.key
            );
            let (width_before, height_before) = (button.width, button.height);
            button.sync_height_for_viewport(HUD_REFERENCE_WIDTH_PX, HUD_REFERENCE_HEIGHT_PX);
            assert_eq!(button.width, width_before, "{}", button.key);
            assert!(
                (button.height - height_before).abs() < 1e-6,
                "{}: {} -> {}",
                button.key,
                height_before,
                button.height
            );
        }
    }

    /// Reproduce la geometría guardada por el bug anterior: centros y
    /// anchos en X con la escala isotrópica 2/1080, aspecto en cociente de
    /// px y alto ya recalcuado por el sync a 1920×1080 (el estado que el
    /// snapshot persistía tras el primer rebuild).
    fn legacyfy(buttons: &mut [PlayerUiButton], texts: &mut [PlayerUiTextBox]) {
        for button in buttons.iter_mut() {
            let (w_px, h_px) = (width_px(button), height_px(button));
            button.center_x *= HUD_REFERENCE_WIDTH_PX / HUD_REFERENCE_HEIGHT_PX;
            button.width = w_px * 2.0 / HUD_REFERENCE_HEIGHT_PX;
            button.source_aspect = w_px / h_px.max(0.01);
            button.height = button.width * HUD_REFERENCE_HEIGHT_PX
                / (HUD_REFERENCE_WIDTH_PX * button.source_aspect);
        }
        for text in texts.iter_mut() {
            let w_px = text.width * HUD_REFERENCE_WIDTH_PX * 0.5;
            text.center_x *= HUD_REFERENCE_WIDTH_PX / HUD_REFERENCE_HEIGHT_PX;
            text.width = w_px * 2.0 / HUD_REFERENCE_HEIGHT_PX;
        }
    }

    #[test]
    fn repair_restores_legacy_flattened_templates_and_is_idempotent() {
        let (mut belt, mut belt_texts) = belt_hud_elements(100);
        // El inventario guardado con el bug isotrópico era el de 56 px: se
        // reproduce desde la plantilla anterior para conservar la firma.
        let (mut inventory, mut inv_texts) = previous_inventory_hud_elements(500);
        legacyfy(&mut belt, &mut belt_texts);
        legacyfy(&mut inventory, &mut inv_texts);
        // La firma aplastada previa (ancha y baja, ~3.16:1 a 1920×1080).
        assert!(width_px(&belt[0]) > 90.0 && height_px(&belt[0]) < 32.0);

        let belt_ids_before: Vec<u32> = belt.iter().map(|b| b.id).collect();
        assert!(repair_legacy_template_geometry(&mut belt, &mut belt_texts));
        assert!(repair_legacy_template_geometry(
            &mut inventory,
            &mut inv_texts
        ));
        assert_eq!(
            belt.iter().map(|b| b.id).collect::<Vec<_>>(),
            belt_ids_before,
            "la reparación conserva ids"
        );
        for slot in &belt {
            assert_slot_square_px(slot, TEMPLATE_SLOT_PX);
        }
        for (slot, text) in belt.iter().zip(&belt_texts) {
            assert_label_inside_slot(text, slot, &slot.key);
        }
        for (number, text) in inv_texts.iter().enumerate().skip(1) {
            let slot = inventory
                .iter()
                .find(|b| b.key == format!("slot_{number}"))
                .unwrap();
            // Reparado el bug isotrópico, el inventario queda en la geometría
            // vigente (72 px cuadrados, cantidades dentro de cada casilla).
            assert_slot_square_px(slot, INVENTORY_SLOT_PX);
            assert_label_inside_slot(text, slot, &slot.key);
        }
        let panel = inventory
            .iter()
            .find(|b| b.key == "inventory_panel")
            .unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
        assert!((height_px(panel) - 452.0).abs() < 1e-4);
        assert!((inv_texts[0].width * HUD_REFERENCE_WIDTH_PX * 0.5 - 240.0).abs() < 1e-4);

        // Idempotente: sin firma antigua ya no cambia nada.
        assert!(!repair_legacy_template_geometry(&mut belt, &mut belt_texts));
        assert!(!repair_legacy_template_geometry(
            &mut inventory,
            &mut inv_texts
        ));
    }

    #[test]
    fn repair_leaves_hand_resized_slots_untouched() {
        let (mut belt, mut belt_texts) = belt_hud_elements(1);
        belt[0].width = 0.20;
        belt[0].height = 0.10;
        belt[0].source_aspect = 2.0;
        belt[0].center_x = 0.33;
        assert!(!repair_legacy_template_geometry(&mut belt, &mut belt_texts));
        assert_eq!(belt[0].width, 0.20);
        assert_eq!(belt[0].height, 0.10);
        assert_eq!(belt[0].center_x, 0.33);
    }

    #[test]
    fn repair_upgrades_previous_inventory_geometry_and_is_idempotent() {
        let (mut buttons, mut texts) = previous_inventory_hud_elements(500);
        let button_ids_before: Vec<u32> = buttons.iter().map(|b| b.id).collect();
        let text_ids_before: Vec<u32> = texts.iter().map(|t| t.id).collect();
        let keys_before: Vec<String> = buttons.iter().map(|b| b.key.clone()).collect();
        // Campos no geométricos editados por el usuario: deben sobrevivir.
        let panel_pos = buttons
            .iter()
            .position(|b| b.key == "inventory_panel")
            .unwrap();
        buttons[panel_pos].background_color = [0.2, 0.3, 0.4, 1.0];
        let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
        buttons[slot2_pos].script_rhai = "fn on_click() {}".to_string();
        let slot3_pos = buttons.iter().position(|b| b.key == "slot_3").unwrap();
        buttons[slot3_pos].visible = false;
        let slot4_pos = buttons.iter().position(|b| b.key == "slot_4").unwrap();
        buttons[slot4_pos].background_color = [0.9, 0.1, 0.1, 1.0];
        texts[0].text = crate::i18n::TextValue::literal("Mi inventario");
        texts[2].text = crate::i18n::TextValue::literal("7");

        assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

        assert_eq!(
            buttons.iter().map(|b| b.id).collect::<Vec<_>>(),
            button_ids_before,
            "el upgrade conserva ids"
        );
        assert_eq!(
            texts.iter().map(|t| t.id).collect::<Vec<_>>(),
            text_ids_before,
            "el upgrade conserva ids de texto"
        );
        assert_eq!(
            buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
            keys_before,
            "el upgrade conserva claves"
        );
        assert_eq!(buttons[panel_pos].background_color, [0.2, 0.3, 0.4, 1.0]);
        assert_eq!(buttons[slot2_pos].script_rhai, "fn on_click() {}");
        assert!(!buttons[slot3_pos].visible);
        assert_eq!(buttons[slot4_pos].background_color, [0.9, 0.1, 0.1, 1.0]);
        assert_eq!(texts[0].text.source_text(), "Mi inventario");
        assert_eq!(texts[2].text.source_text(), "7");

        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
        assert!((height_px(panel) - 452.0).abs() < 1e-4);
        for (number, text) in texts.iter().enumerate().skip(1) {
            let slot = buttons
                .iter()
                .find(|b| b.key == format!("slot_{number}"))
                .unwrap();
            assert_slot_square_px(slot, INVENTORY_SLOT_PX);
            assert_label_inside_slot(text, slot, &slot.key);
        }

        // Idempotente: ya en la geometría vigente no cambia nada más.
        assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
    }

    #[test]
    fn repair_upgrades_previous_but_leaves_hand_moved_or_resized_slots_untouched() {
        let (mut buttons, mut texts) = previous_inventory_hud_elements(500);
        let slot1_pos = buttons.iter().position(|b| b.key == "slot_1").unwrap();
        buttons[slot1_pos].width = 0.20;
        buttons[slot1_pos].height = 0.10;
        buttons[slot1_pos].source_aspect = 2.0;
        buttons[slot1_pos].center_x = 0.33;
        buttons[slot1_pos].center_y = 0.33;
        let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
        let slot2_center_x = buttons[slot2_pos].center_x + 0.1;
        buttons[slot2_pos].center_x = slot2_center_x;
        let quantity1_before = (texts[1].center_x, texts[1].center_y, texts[1].width);
        let quantity2_before = (texts[2].center_x, texts[2].center_y, texts[2].width);

        assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

        // Manuales: intactos (geometría y cantidad asociada).
        assert_eq!(buttons[slot1_pos].width, 0.20);
        assert_eq!(buttons[slot1_pos].height, 0.10);
        assert_eq!(buttons[slot1_pos].center_x, 0.33);
        assert_eq!(
            (texts[1].center_x, texts[1].center_y, texts[1].width),
            quantity1_before
        );
        assert_eq!(buttons[slot2_pos].center_x, slot2_center_x);
        assert_slot_square_px(&buttons[slot2_pos], PREVIOUS_INVENTORY_SLOT_PX);
        assert_eq!(
            (texts[2].center_x, texts[2].center_y, texts[2].width),
            quantity2_before
        );
        // El resto sí migra a la geometría vigente.
        let slot3 = buttons.iter().find(|b| b.key == "slot_3").unwrap();
        assert_slot_square_px(slot3, INVENTORY_SLOT_PX);
        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
        assert!((height_px(panel) - 452.0).abs() < 1e-4);

        // Idempotente también con manuales presentes.
        assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
    }

    #[test]
    fn panel_contains_title_and_grid_after_effective_rect_at_various_aspects() {
        // Maquinaria vigente de render: `effective_hud_rect` aplica la
        // escala uniforme del layout autorado (nunca muta el modelo), así
        // que los aires declarados se conservan proporcionalmente a
        // cualquier aspecto: en px de referencia el aire renderizado es
        // `declarado × fy` y en px del viewport es `declarado × s`, siempre
        // > 0 para el aire compacto de 40 px (a 16:9, s = 1 y los aires
        // son exactamente los declarados).
        use crate::player_ui::config::{
            HasUiHudRect, effective_hud_rect, hud_layout_factors, hud_layout_scale,
        };
        let (buttons, texts) = inventory_hud_elements(500);
        assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
        let panel_authored = buttons
            .iter()
            .find(|b| b.key == "inventory_panel")
            .unwrap()
            .ui_hud_rect();
        let title_authored = texts[0].ui_hud_rect();
        let to_ref_px_y = |ndc: f32| ndc * HUD_REFERENCE_HEIGHT_PX * 0.5;
        for (vw, vh) in [
            (1920.0, 1080.0), // 16:9 de referencia
            (2560.0, 1080.0), // panorámico 21:9
            (1280.0, 960.0),  // 4:3
            (1080.0, 1920.0), // retrato 9:16
            (800.0, 1000.0),  // retrato estrecho
        ] {
            let (_fx, fy) = hud_layout_factors(vw, vh);
            let s = hud_layout_scale(vw, vh);
            let panel = effective_hud_rect(panel_authored, vw, vh);
            let (py0, py1) = (
                panel.center_y - panel.height * 0.5,
                panel.center_y + panel.height * 0.5,
            );
            let title = effective_hud_rect(title_authored, vw, vh);
            let title_top = title.center_y + title.height * 0.5;
            let title_bottom = title.center_y - title.height * 0.5;
            assert!(
                title_top < py1 && title_bottom > py0,
                "{vw}x{vh}: título ({title_bottom}..{title_top}) fuera del panel ({py0}..{py1})"
            );
            let mut last_row_bottom = f32::INFINITY;
            for slot in buttons.iter().filter(|b| b.key.starts_with("slot_")) {
                let eff = effective_hud_rect(slot.ui_hud_rect(), vw, vh);
                let (slot_bottom, slot_top) = (
                    eff.center_y - eff.height * 0.5,
                    eff.center_y + eff.height * 0.5,
                );
                assert!(
                    slot_top < py1 && slot_bottom > py0,
                    "{vw}x{vh}: {} fuera del panel",
                    slot.key
                );
                last_row_bottom = last_row_bottom.min(slot_bottom);
            }
            let top_air_ndc = py1 - title_top;
            let bottom_air_ndc = last_row_bottom - py0;
            assert!(
                top_air_ndc > 0.0,
                "{vw}x{vh}: aire superior {top_air_ndc} NDC"
            );
            assert!(
                bottom_air_ndc > 0.0,
                "{vw}x{vh}: aire inferior {bottom_air_ndc} NDC"
            );
            // Aires en px de referencia tras la transformación: declarados
            // × fy, estrictamente menores que los anteriores 88 px × fy.
            let top_air_ref_px = to_ref_px_y(top_air_ndc);
            let bottom_air_ref_px = to_ref_px_y(bottom_air_ndc);
            assert!(
                (top_air_ref_px - INVENTORY_PANEL_TOP_PX * fy).abs() < 1e-3,
                "{vw}x{vh}: aire superior {top_air_ref_px} px ref"
            );
            assert!(
                (bottom_air_ref_px - INVENTORY_PANEL_PADDING_BOTTOM_PX * fy).abs() < 1e-3,
                "{vw}x{vh}: aire inferior {bottom_air_ref_px} px ref"
            );
            assert!(
                top_air_ref_px < 88.0 * fy && bottom_air_ref_px < 88.0 * fy,
                "{vw}x{vh}: aires no menores que los anteriores de 88 px"
            );
            // Aires en px del viewport actual: declarados × s > 0 también
            // en el aspecto más estrecho (no raspa el borde).
            let top_air_viewport_px = top_air_ndc * vh * 0.5;
            let bottom_air_viewport_px = bottom_air_ndc * vh * 0.5;
            let expected_top_px = INVENTORY_PANEL_TOP_PX * s;
            let expected_bottom_px = INVENTORY_PANEL_PADDING_BOTTOM_PX * s;
            assert!(
                top_air_viewport_px > 0.0 && (top_air_viewport_px - expected_top_px).abs() < 1e-3,
                "{vw}x{vh}: aire superior {top_air_viewport_px} px viewport"
            );
            assert!(
                bottom_air_viewport_px > 0.0
                    && (bottom_air_viewport_px - expected_bottom_px).abs() < 1e-3,
                "{vw}x{vh}: aire inferior {bottom_air_viewport_px} px viewport"
            );
            // El modelo autorado no se muta al renderizar a otro aspecto.
            assert_eq!(
                buttons
                    .iter()
                    .find(|b| b.key == "inventory_panel")
                    .unwrap()
                    .height,
                panel_authored.height
            );
        }
    }

    #[test]
    fn migration_deletes_close_and_enlarges_intermediate_panel_idempotently() {
        // Estado guardado intermedio: plantilla de 72 px con el panel corto
        // y el antiguo cerrar ficticio presente.
        let (mut buttons, mut texts) = intermediate_inventory_hud_elements(500);
        buttons.push(template_button(
            9000,
            "inventory_close",
            "X",
            0.15,
            0.2,
            INVENTORY_CLOSE_PX,
            INVENTORY_CLOSE_PX,
            2,
        ));
        let panel_pos = buttons
            .iter()
            .position(|b| b.key == "inventory_panel")
            .unwrap();
        buttons[panel_pos].background_color = [0.2, 0.3, 0.4, 1.0];
        let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
        buttons[slot2_pos].script_rhai = "fn on_click() {}".to_string();
        texts[0].text = crate::i18n::TextValue::literal("Mi inventario");

        // Secuencia del `ensure`: primero borrar el cerrar, luego reparar.
        assert!(remove_inventory_close_button(&mut buttons));
        assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
        assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

        assert_eq!(buttons[panel_pos].background_color, [0.2, 0.3, 0.4, 1.0]);
        assert_eq!(buttons[slot2_pos].script_rhai, "fn on_click() {}");
        assert_eq!(texts[0].text.source_text(), "Mi inventario");
        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
        assert!((height_px(panel) - 452.0).abs() < 1e-4);
        for slot in buttons.iter().filter(|b| b.key.starts_with("slot_")) {
            assert_slot_square_px(slot, INVENTORY_SLOT_PX);
        }

        // Idempotente: ni borrado ni reparación cambian nada más.
        assert!(!remove_inventory_close_button(&mut buttons));
        assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
    }

    #[test]
    fn migration_compacts_tall_548_panel_to_452_idempotently_without_close() {
        // Estado guardado alto: plantilla de 72 px con el panel holgado de
        // 456×548 px (aires de 88 px), ya pasado por el sync de alto de una
        // sesión panorámica (el alto guardado no forma parte de la firma).
        let (mut buttons, mut texts) = tall_inventory_hud_elements(500);
        let panel_before = buttons
            .iter()
            .find(|b| b.key == "inventory_panel")
            .unwrap()
            .clone();
        assert!((width_px(&panel_before) - 456.0).abs() < 1e-4);
        assert!((height_px(&panel_before) - 548.0).abs() < 1e-4);
        for button in &mut buttons {
            button.sync_height_for_viewport(2560.0, 1080.0);
        }
        // Casilla recolocada a mano fuera de firma: debe quedar intacta,
        // junto con su cantidad, mientras el resto se compacta.
        let slot1_pos = buttons.iter().position(|b| b.key == "slot_1").unwrap();
        buttons[slot1_pos].center_x += 0.1;
        let manual_geometry = {
            let slot = &buttons[slot1_pos];
            (
                slot.center_x,
                slot.center_y,
                slot.width,
                slot.height,
                slot.source_aspect,
            )
        };
        let quantity1_before = (texts[1].center_x, texts[1].center_y, texts[1].width);
        // Campos no geométricos editados por el usuario: deben sobrevivir.
        let panel_pos = buttons
            .iter()
            .position(|b| b.key == "inventory_panel")
            .unwrap();
        buttons[panel_pos].background_color = [0.2, 0.3, 0.4, 1.0];
        let slot2_pos = buttons.iter().position(|b| b.key == "slot_2").unwrap();
        buttons[slot2_pos].script_rhai = "fn on_click() {}".to_string();
        texts[0].text = crate::i18n::TextValue::literal("Mi inventario");
        texts[2].text = crate::i18n::TextValue::literal("7");
        let button_ids_before: Vec<u32> = buttons.iter().map(|b| b.id).collect();
        let text_ids_before: Vec<u32> = texts.iter().map(|t| t.id).collect();
        let keys_before: Vec<String> = buttons.iter().map(|b| b.key.clone()).collect();
        buttons.push(template_button(
            9000,
            "inventory_close",
            "X",
            0.15,
            0.2,
            INVENTORY_CLOSE_PX,
            INVENTORY_CLOSE_PX,
            2,
        ));

        // Secuencia del `ensure` de ambos motores: borrar cerrar, reparar.
        assert!(remove_inventory_close_button(&mut buttons));
        assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

        // Sin cerrar reintroducido, con ids/claves y campos editados intactos.
        assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
        assert_eq!(
            buttons.iter().map(|b| b.id).collect::<Vec<_>>(),
            button_ids_before,
            "la compactación conserva ids"
        );
        assert_eq!(
            texts.iter().map(|t| t.id).collect::<Vec<_>>(),
            text_ids_before,
            "la compactación conserva ids de texto"
        );
        assert_eq!(
            buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
            keys_before,
            "la compactación conserva claves"
        );
        assert_eq!(buttons[panel_pos].background_color, [0.2, 0.3, 0.4, 1.0]);
        assert_eq!(buttons[slot2_pos].script_rhai, "fn on_click() {}");
        assert_eq!(texts[0].text.source_text(), "Mi inventario");
        assert_eq!(texts[2].text.source_text(), "7");
        // Manual intacto (casilla y cantidad asociada).
        let manual_after = &buttons[slot1_pos];
        assert_eq!(
            (
                manual_after.center_x,
                manual_after.center_y,
                manual_after.width,
                manual_after.height,
                manual_after.source_aspect,
            ),
            manual_geometry
        );
        assert_eq!(
            (texts[1].center_x, texts[1].center_y, texts[1].width),
            quantity1_before
        );

        // Panel compacto recolocado desde la firma alta: 456×452 px con
        // aires de 40 px arriba (título) y abajo (última fila).
        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
        assert!((height_px(panel) - 452.0).abs() < 1e-4);
        let expected_aspect = source_aspect_from_ndc_rect(
            panel.width,
            panel.height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        );
        assert!(
            (panel.source_aspect - expected_aspect).abs() < 1e-6,
            "aspecto del panel {} != {expected_aspect}",
            panel.source_aspect
        );
        for (number, text) in texts.iter().enumerate().skip(1) {
            if number == 1 {
                continue; // cantidad de la casilla manual, intacta arriba
            }
            let slot = buttons
                .iter()
                .find(|b| b.key == format!("slot_{number}"))
                .unwrap();
            assert_slot_square_px(slot, INVENTORY_SLOT_PX);
            assert_label_inside_slot(text, slot, &slot.key);
        }
        let to_px_y = |ndc: f32| ndc * HUD_REFERENCE_HEIGHT_PX * 0.5;
        let (py0, py1) = (
            panel.center_y - panel.height * 0.5,
            panel.center_y + panel.height * 0.5,
        );
        let title = &texts[0];
        let title_air_px = to_px_y(py1 - (title.center_y + title.height * 0.5));
        assert!(
            (title_air_px - INVENTORY_PANEL_TOP_PX).abs() < 1e-3,
            "aire superior {title_air_px} px"
        );
        let last_row_bottom = buttons
            .iter()
            .filter(|b| b.key.starts_with("slot_"))
            .map(|s| s.center_y - s.height * 0.5)
            .fold(f32::INFINITY, f32::min);
        let bottom_air_px = to_px_y(last_row_bottom - py0);
        assert!(
            (bottom_air_px - INVENTORY_PANEL_PADDING_BOTTOM_PX).abs() < 1e-3,
            "aire inferior {bottom_air_px} px"
        );

        // Idempotente: sin cerrar que borrar ni firma que migrar.
        assert!(!remove_inventory_close_button(&mut buttons));
        assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        assert!((height_px(panel) - 452.0).abs() < 1e-4);
        assert!(!buttons.iter().any(|b| b.key == "inventory_close"));
    }

    #[test]
    fn migration_normalizes_panel_with_unpaired_saved_aspect() {
        // Estado real tras rondas de guardado/sync en el editor: altos ya
        // sincronizados a un viewport panorámico y aspecto del panel ya no
        // emparejado con la plantilla (recalculado en otra sesión). La firma
        // centro+ancho+aspecto sola no emparejaba el panel y lo dejaba corto
        // con título y última fila fuera; la normalización debe cubrirlo
        // cuando la plantilla está detectada por sus casillas.
        let (mut buttons, mut texts) = previous_inventory_hud_elements(500);
        buttons.push(template_button(
            9000,
            "inventory_close",
            "X",
            0.15,
            0.2,
            INVENTORY_CLOSE_PX,
            INVENTORY_CLOSE_PX,
            2,
        ));
        for button in &mut buttons {
            button.sync_height_for_viewport(2560.0, 1080.0);
        }
        let panel_pos = buttons
            .iter()
            .position(|b| b.key == "inventory_panel")
            .unwrap();
        buttons[panel_pos].source_aspect =
            buttons[panel_pos].width / buttons[panel_pos].height.max(0.01);

        assert!(remove_inventory_close_button(&mut buttons));
        assert!(repair_legacy_template_geometry(&mut buttons, &mut texts));

        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        assert!((width_px(panel) - 456.0).abs() < 1e-4);
        assert!((height_px(panel) - 452.0).abs() < 1e-4);
        let expected_aspect = source_aspect_from_ndc_rect(
            panel.width,
            panel.height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        );
        assert!(
            (panel.source_aspect - expected_aspect).abs() < 1e-6,
            "aspecto del panel {} != {expected_aspect}",
            panel.source_aspect
        );
        for slot in buttons.iter().filter(|b| b.key.starts_with("slot_")) {
            assert_slot_square_px(slot, INVENTORY_SLOT_PX);
        }
        // Idempotente.
        assert!(!remove_inventory_close_button(&mut buttons));
        assert!(!repair_legacy_template_geometry(&mut buttons, &mut texts));
    }

    #[test]
    fn unknown_template_kind_is_none() {
        assert!(template_elements("nope", 1).is_none());
        assert!(template_elements("belt", 7).is_some());
        assert!(template_elements("inventory", 7).is_some());
    }
}
