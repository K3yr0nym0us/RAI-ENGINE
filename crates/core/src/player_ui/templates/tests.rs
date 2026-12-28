pub(super) use std::collections::HashSet;

pub(super) use super::super::config::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiButton, PlayerUiTextBox,
    source_aspect_from_ndc_rect,
};
pub(super) use super::constants::{INVENTORY_PANEL_TOP_PX, px_to_ndc_y};
pub(super) use super::*;

mod belt;
mod inventory;

pub(super) fn all_ids(buttons: &[PlayerUiButton], texts: &[PlayerUiTextBox]) -> Vec<u32> {
    buttons
        .iter()
        .map(|b| b.id)
        .chain(texts.iter().map(|t| t.id))
        .collect()
}

pub(super) fn assert_consecutive_unique(ids: &[u32], start_id: u32) {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    let expected: Vec<u32> = (0..ids.len() as u32).map(|i| start_id + i).collect();
    assert_eq!(sorted, expected);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
}

pub(super) fn assert_editable(buttons: &[PlayerUiButton], texts: &[PlayerUiTextBox]) {
    assert!(buttons.iter().all(|b| !b.locked && b.visible));
    assert!(texts.iter().all(|t| !t.locked));
}

pub(super) fn distinct_sorted(values: &[f32]) -> Vec<f32> {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    sorted.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    sorted
}

pub(super) fn width_px(button: &PlayerUiButton) -> f32 {
    button.width * HUD_REFERENCE_WIDTH_PX * 0.5
}

pub(super) fn height_px(button: &PlayerUiButton) -> f32 {
    button.height * HUD_REFERENCE_HEIGHT_PX * 0.5
}

pub(super) fn assert_slot_square_px(button: &PlayerUiButton, expected_px: f32) {
    assert!(
        (width_px(button) - expected_px).abs() < 1e-4,
        "{}: ancho {} px",
        button.role,
        width_px(button)
    );
    assert!(
        (height_px(button) - expected_px).abs() < 1e-4,
        "{}: alto {} px",
        button.role,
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
        button.role,
        button.source_aspect
    );
}

pub(super) fn assert_label_inside_slot(text: &PlayerUiTextBox, slot: &PlayerUiButton, what: &str) {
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
