use super::super::config::{PlayerUiButton, PlayerUiTextBox};
use super::builders::{template_button, template_text};
use super::constants::{
    BELT_SLOT_COUNT, SLOT_BORDER_SELECTED, TEMPLATE_LABEL_PX, TEMPLATE_SLOT_GAP_PX,
    TEMPLATE_SLOT_PX, px_to_ndc_x, px_to_ndc_y,
};
use super::helpers::template_slot_number;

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
    let number = template_slot_number(&button.role, "belt_")?;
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
        if template_slot_number(&button.role, "belt_").is_none() {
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
        .filter(|button| template_slot_number(&button.role, "belt_").is_some())
        .filter_map(|button| belt_number_text(texts, button).map(|text| text.id))
        .collect();
    for button in buttons.iter_mut() {
        if template_slot_number(&button.role, "belt_").is_some() {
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
