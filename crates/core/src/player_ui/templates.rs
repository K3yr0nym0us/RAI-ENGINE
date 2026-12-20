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

mod belt;
mod builders;
mod constants;
mod dispatch;
mod helpers;
mod inventory;
mod repair;
mod template_macro;

#[cfg(test)]
mod tests;

pub use belt::{belt_group_visible, belt_hud_elements, set_belt_group_visible};
pub use constants::{
    BELT_SLOT_COUNT, INVENTORY_COLUMNS, INVENTORY_PANEL_PADDING_BOTTOM_PX,
    INVENTORY_PANEL_PADDING_X_PX, INVENTORY_ROWS, INVENTORY_SLOT_GAP_PX, INVENTORY_SLOT_PX,
    TEMPLATE_LABEL_PX, TEMPLATE_SLOT_GAP_PX, TEMPLATE_SLOT_PX,
};
pub use dispatch::template_elements;
pub use inventory::inventory_hud_elements;
pub use repair::{remove_inventory_close_button, repair_legacy_template_geometry};
