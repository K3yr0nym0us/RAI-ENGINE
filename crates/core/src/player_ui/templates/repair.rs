use super::super::config::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiButton, PlayerUiTextBox,
};
use super::belt::belt_hud_elements;
use super::constants::{
    BELT_SLOT_COUNT, INVENTORY_CLOSE_PX, INVENTORY_COLUMNS, INVENTORY_HEADER_HEIGHT_PX,
    INVENTORY_ROWS, PREVIOUS_INVENTORY_HEADER_GAP_PX, PREVIOUS_INVENTORY_PANEL_PADDING_BOTTOM_PX,
    PREVIOUS_INVENTORY_PANEL_PADDING_X_PX, PREVIOUS_INVENTORY_PANEL_TOP_PX,
    PREVIOUS_INVENTORY_SLOT_GAP_PX, PREVIOUS_INVENTORY_SLOT_PX, TEMPLATE_SLOT_PX, px_to_ndc_y,
};
use super::helpers::{approx_eq, template_slot_number};
use super::inventory::{
    intermediate_inventory_hud_elements, inventory_hud_elements, previous_inventory_hud_elements,
    tall_inventory_hud_elements,
};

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
