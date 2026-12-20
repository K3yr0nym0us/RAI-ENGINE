use super::super::config::{PlayerUiButton, PlayerUiTextBox};
use super::belt::belt_hud_elements;
use super::inventory::inventory_hud_elements;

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
