//! Plantillas HUD editables de cinturón e inventario (placeholders).
//!
//! Solo datos puros sobre los tipos existentes (`PlayerUiButton` y
//! `PlayerUiTextBox`): ningún render nuevo. Los constructores devuelven los
//! elementos ya compuestos con ids consecutivos desde `start_id` (el asignador
//! del motor, `player_ui_text_next_id`) y claves semánticas estables para
//! scripts (`belt_1..=belt_9`, `slot_1..=slot_20`, `inventory_panel`,
//! `inventory_close`). Las cajas de texto (números del cinturón, título y
//! cantidades del inventario) no tienen clave en el modelo: su identidad es
//! el id y su posición junto al slot que acompañan.

use crate::i18n::TextValue;

use super::config::{HUD_REFERENCE_HEIGHT_PX, PlayerUiButton, PlayerUiTextBox};

/// Px de referencia (a 1080p) de un slot del cinturón/inventario.
pub const TEMPLATE_SLOT_PX: f32 = 56.0;
/// Hueco entre slots consecutivos, en px de referencia.
pub const TEMPLATE_SLOT_GAP_PX: f32 = 8.0;
/// Slots del cinturón (hotbar clásica).
pub const BELT_SLOT_COUNT: usize = 9;
/// Rejilla del inventario.
pub const INVENTORY_COLUMNS: usize = 5;
pub const INVENTORY_ROWS: usize = 4;

/// Fondo de un slot vacío (translúcido para no tapar la escena).
const SLOT_BACKGROUND: [f32; 4] = [0.10, 0.11, 0.14, 0.92];
/// Borde normal de un slot.
const SLOT_BORDER: [f32; 4] = [0.55, 0.60, 0.68, 1.0];
/// Borde/acento del slot seleccionado (el primero del cinturón).
const SLOT_BORDER_SELECTED: [f32; 4] = [1.0, 0.72, 0.25, 1.0];
/// Fondo del panel del inventario (semitransparente, como un menú).
const PANEL_BACKGROUND: [f32; 4] = [0.07, 0.08, 0.11, 0.88];
/// Fondo del botón de cerrar del inventario.
const CLOSE_BACKGROUND: [f32; 4] = [0.55, 0.16, 0.16, 1.0];
/// Tinta de los textos de plantilla (números, título, cantidades).
const TEMPLATE_TEXT_COLOR: [f32; 4] = [0.95, 0.96, 0.98, 1.0];

/// Px de referencia a 1080p → NDC (escala isotrópica `2 / 1080`).
fn px_to_ndc(px: f32) -> f32 {
    px * 2.0 / HUD_REFERENCE_HEIGHT_PX
}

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
        width: px_to_ndc(width_px),
        height: px_to_ndc(height_px),
        source_aspect: (width_px / height_px.max(0.01)).max(0.01),
        z_index,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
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
        width: px_to_ndc(width_px),
        height: px_to_ndc(height_px),
        z_index,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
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
    let center_y = -1.0 + px_to_ndc(24.0 + slot * 0.5);
    let first_center_x = -px_to_ndc(total_px * 0.5) + px_to_ndc(slot * 0.5);

    let mut buttons = Vec::with_capacity(BELT_SLOT_COUNT);
    let mut texts = Vec::with_capacity(BELT_SLOT_COUNT);
    let mut next_id = start_id;
    for index in 0..BELT_SLOT_COUNT {
        let center_x = first_center_x + px_to_ndc(step * index as f32);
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

        let inset = slot * 0.5 - 11.0;
        texts.push(template_text(
            next_id,
            &format!("{}", index + 1),
            center_x - px_to_ndc(inset),
            center_y + px_to_ndc(inset),
            22.0,
            22.0,
            16.0,
            1,
        ));
        next_id = next_id.saturating_add(1);
    }
    (buttons, texts)
}

/// Inventario: panel central semitransparente con título, botón de cerrar y
/// una rejilla de 5×4 slots (`slot_1..=slot_20`), cada uno con su caja de
/// cantidad (vacía = sin contar). z_index: panel (0) < slots (1) < textos
/// y cerrar (2).
#[must_use]
pub fn inventory_hud_elements(start_id: u32) -> (Vec<PlayerUiButton>, Vec<PlayerUiTextBox>) {
    let slot = TEMPLATE_SLOT_PX;
    let step = slot + TEMPLATE_SLOT_GAP_PX;
    let grid_w_px = step * INVENTORY_COLUMNS as f32 - TEMPLATE_SLOT_GAP_PX;
    let grid_h_px = step * INVENTORY_ROWS as f32 - TEMPLATE_SLOT_GAP_PX;
    let panel_w_px = grid_w_px + 32.0;
    let panel_h_px = 16.0 + 32.0 + 12.0 + grid_h_px + 16.0;
    let panel_w = px_to_ndc(panel_w_px);
    let panel_h = px_to_ndc(panel_h_px);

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

    let title = template_text(
        take_id(),
        "Inventory",
        0.0,
        panel_h * 0.5 - px_to_ndc(32.0),
        240.0,
        32.0,
        24.0,
        2,
    );

    let close_center_x = panel_w * 0.5 - px_to_ndc(32.0);
    let close_center_y = panel_h * 0.5 - px_to_ndc(32.0);
    let mut close = template_button(
        take_id(),
        "inventory_close",
        "X",
        close_center_x,
        close_center_y,
        32.0,
        32.0,
        2,
    );
    close.background_color = CLOSE_BACKGROUND;
    close.font_size = 18.0;
    close.padding_x = 4.0;
    close.padding_y = 4.0;

    let grid_top = panel_h * 0.5 - px_to_ndc(16.0 + 32.0 + 12.0);
    let first_slot_x = -px_to_ndc(grid_w_px * 0.5) + px_to_ndc(slot * 0.5);
    let mut buttons = vec![panel, close];
    let mut texts = vec![title];
    buttons.reserve(INVENTORY_COLUMNS * INVENTORY_ROWS);
    texts.reserve(INVENTORY_COLUMNS * INVENTORY_ROWS);
    for row in 0..INVENTORY_ROWS {
        let center_y = grid_top - px_to_ndc(slot * 0.5) - px_to_ndc(step * row as f32);
        for col in 0..INVENTORY_COLUMNS {
            let number = row * INVENTORY_COLUMNS + col + 1;
            let center_x = first_slot_x + px_to_ndc(step * col as f32);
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
                center_x + px_to_ndc(slot * 0.5 - 14.0),
                center_y - px_to_ndc(slot * 0.5 - 10.0),
                28.0,
                20.0,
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
        assert!((bottom_margin - px_to_ndc(24.0)).abs() < 1e-6);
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
    fn inventory_grid_is_5x4_inside_the_panel_with_ordered_z() {
        let (buttons, texts) = inventory_hud_elements(500);
        assert_consecutive_unique(&all_ids(&buttons, &texts), 500);
        assert_editable(&buttons, &texts);

        let panel = buttons.iter().find(|b| b.key == "inventory_panel").unwrap();
        let close = buttons.iter().find(|b| b.key == "inventory_close").unwrap();
        assert_eq!(close.text.source_text(), "X");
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
        // Título y cantidades por encima de los slots; cerrar también dentro.
        assert!(texts.iter().all(|t| t.z_index == 2));
        assert_eq!(close.z_index, 2);
        assert!(close.center_x + close.width * 0.5 <= px1);
        assert!(close.center_y + close.height * 0.5 <= py1);
        assert_eq!(texts[0].text.source_text(), "Inventory");
        assert!(texts[1..].iter().all(|t| t.text.source_text() == ""));
    }

    #[test]
    fn unknown_template_kind_is_none() {
        assert!(template_elements("nope", 1).is_none());
        assert!(template_elements("belt", 7).is_some());
        assert!(template_elements("inventory", 7).is_some());
    }
}
