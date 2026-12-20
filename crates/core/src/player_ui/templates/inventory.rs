use super::super::config::{PlayerUiButton, PlayerUiTextBox};
use super::builders::{template_button, template_text};
use super::constants::{
    INVENTORY_COLUMNS, INVENTORY_HEADER_GAP_PX, INVENTORY_HEADER_HEIGHT_PX,
    INVENTORY_PANEL_PADDING_BOTTOM_PX, INVENTORY_PANEL_PADDING_X_PX, INVENTORY_PANEL_TOP_PX,
    INVENTORY_ROWS, INVENTORY_SLOT_GAP_PX, INVENTORY_SLOT_PX, PANEL_BACKGROUND,
    PREVIOUS_INVENTORY_HEADER_GAP_PX, PREVIOUS_INVENTORY_PANEL_PADDING_BOTTOM_PX,
    PREVIOUS_INVENTORY_PANEL_PADDING_X_PX, PREVIOUS_INVENTORY_PANEL_TOP_PX,
    PREVIOUS_INVENTORY_SLOT_GAP_PX, PREVIOUS_INVENTORY_SLOT_PX,
    PREVIOUS_TALL_INVENTORY_PANEL_PADDING_BOTTOM_PX, PREVIOUS_TALL_INVENTORY_PANEL_TOP_PX,
    TEMPLATE_LABEL_PX, px_to_ndc_x, px_to_ndc_y,
};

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
pub(super) fn previous_inventory_hud_elements(
    start_id: u32,
) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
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
pub(super) fn intermediate_inventory_hud_elements(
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
pub(super) fn tall_inventory_hud_elements(
    start_id: u32,
) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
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
