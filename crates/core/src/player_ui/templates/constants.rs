use super::super::config::{HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX};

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
pub(super) const INVENTORY_PANEL_TOP_PX: f32 = 40.0;
/// Altura de la cabecera del inventario (solo el título), en px.
pub(super) const INVENTORY_HEADER_HEIGHT_PX: f32 = 32.0;
/// Hueco entre la cabecera y la primera fila de la rejilla, en px.
pub(super) const INVENTORY_HEADER_GAP_PX: f32 = 16.0;
/// Lado del antiguo botón cerrar del inventario, en px de referencia. Solo
/// queda como firma de la plantilla anterior en la reparación del bug
/// isotrópico: la plantilla vigente ya no crea ese botón (el cierre real es
/// TAB/ESC del menú) y el `ensure` de los motores lo elimina de los
/// proyectos existentes.
pub(super) const INVENTORY_CLOSE_PX: f32 = 32.0;

// Geometría de la plantilla de inventario ANTERIOR (slots de 56 px con gap
// de 8 px y panel de 344×324 px): solo se usa como firma exacta del upgrade
// en `repair_legacy_template_geometry`, nunca para crear elementos nuevos.
pub(super) const PREVIOUS_INVENTORY_SLOT_PX: f32 = 56.0;
pub(super) const PREVIOUS_INVENTORY_SLOT_GAP_PX: f32 = 8.0;
pub(super) const PREVIOUS_INVENTORY_PANEL_PADDING_X_PX: f32 = 16.0;
pub(super) const PREVIOUS_INVENTORY_PANEL_TOP_PX: f32 = 16.0;
pub(super) const PREVIOUS_INVENTORY_HEADER_GAP_PX: f32 = 12.0;
pub(super) const PREVIOUS_INVENTORY_PANEL_PADDING_BOTTOM_PX: f32 = 16.0;

// Aire vertical de la plantilla alta intermedia (panel 456×548 px con
// 88 px arriba/abajo): solo se usa como firma exacta para bajar esos
// paneles ya creados a la altura compacta vigente (456×452 px).
pub(super) const PREVIOUS_TALL_INVENTORY_PANEL_TOP_PX: f32 = 88.0;
pub(super) const PREVIOUS_TALL_INVENTORY_PANEL_PADDING_BOTTOM_PX: f32 = 88.0;

/// Fondo de un slot vacío (translúcido para no tapar la escena).
pub(super) const SLOT_BACKGROUND: [f32; 4] = [0.10, 0.11, 0.14, 0.92];
/// Borde normal de un slot.
pub(super) const SLOT_BORDER: [f32; 4] = [0.55, 0.60, 0.68, 1.0];
/// Borde/acento del slot seleccionado (el primero del cinturón).
pub(super) const SLOT_BORDER_SELECTED: [f32; 4] = [1.0, 0.72, 0.25, 1.0];
/// Fondo del panel del inventario (semitransparente, como un menú).
pub(super) const PANEL_BACKGROUND: [f32; 4] = [0.07, 0.08, 0.11, 0.88];
/// Tinta de los textos de plantilla (números, título, cantidades).
pub(super) const TEMPLATE_TEXT_COLOR: [f32; 4] = [0.95, 0.96, 0.98, 1.0];

/// Px de referencia 1920×1080 → NDC del eje X (`px·2/1920`).
///
/// La conversión es por eje (como `button_size_ndc_for_text` y el rectado
/// NDC→puntos de los motores): usar la escala del alto (`2/1080`) también
/// para el ancho inflaba cada casilla 1.78× en horizontal y, combinado con
/// el `sync_height_for_viewport` de rebuild/import (que deriva el alto de
/// `width`/`source_aspect`), dejaba los slots con relación ~3.16:1.
pub(super) fn px_to_ndc_x(px: f32) -> f32 {
    px * 2.0 / HUD_REFERENCE_WIDTH_PX
}

/// Px de referencia 1920×1080 → NDC del eje Y (`px·2/1080`).
pub(super) fn px_to_ndc_y(px: f32) -> f32 {
    px * 2.0 / HUD_REFERENCE_HEIGHT_PX
}

/// Caja de número (cinturón) / cantidad (inventario) de un slot, en px de
/// referencia 1920×1080 por eje: debe medirse igual que el slot (56×56).
pub const TEMPLATE_LABEL_PX: f32 = 22.0;
