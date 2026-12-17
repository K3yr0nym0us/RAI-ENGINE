//! Undo/redo del HUD Player UI compartido entre motores (snapshot por pantalla en edición).
//!
//! La única pieza dependiente del motor es la sesión de dibujo de objetos (`D`),
//! que sigue viviendo en `config_2d/3d::player_ui::object`.

use std::collections::HashMap;

use super::config::{
    PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiRadioGroup,
    PlayerUiRange, PlayerUiSelect, PlayerUiTextBox, PlayerUiTextInput,
};

/// Snapshot de una pantalla del HUD, independiente del motor.
#[derive(Clone, Debug)]
pub struct PlayerUiHudUndoSnapshot<D = ()> {
    pub key: String,
    pub text_boxes: Vec<PlayerUiTextBox>,
    pub buttons: Vec<PlayerUiButton>,
    pub images: Vec<PlayerUiImage>,
    pub objects: Vec<PlayerUiObject>,
    pub text_inputs: Vec<PlayerUiTextInput>,
    pub ranges: Vec<PlayerUiRange>,
    pub selects: Vec<PlayerUiSelect>,
    pub radios: Vec<PlayerUiRadioGroup>,
    pub life_bars: Vec<PlayerUiLifeBar>,
    pub object_draw: Option<D>,
    pub text_next_id: u32,
    pub selected_text_id: Option<u32>,
    pub selected_button_id: Option<u32>,
    pub selected_image_id: Option<u32>,
    pub selected_object_id: Option<u32>,
    pub selected_text_input_id: Option<u32>,
    pub selected_range_id: Option<u32>,
    pub selected_select_id: Option<u32>,
    pub selected_radio_id: Option<u32>,
    pub selected_life_bar_id: Option<u32>,
    pub marked_elements: Vec<crate::player_ui::text_input::types::PlayerUiHitTarget>,
    pub text_editing_id: Option<u32>,
}

/// Inserta el vector de la pantalla, o lo elimina si quedó vacío.
pub fn restore_hud_vec<T: Clone>(map: &mut HashMap<String, Vec<T>>, key: &str, value: Vec<T>) {
    if value.is_empty() {
        map.remove(key);
    } else {
        map.insert(key.to_string(), value);
    }
}

/// Genera en el motor el alias `PlayerUiHudUndoSnapshot` y el `impl State` de undo.
///
/// `on_push` es el nombre de un método `&self` opcional que el motor 3D invoca
/// tras apilar el undo (sincronización de escenas del editor).
#[macro_export]
macro_rules! player_ui_hud_undo_impl {
    (
        $state:ty,
        $undo_action:ident,
        $object_draw:ty
        $(, on_push = $on_push:ident)?
        $(,)?
    ) => {
        /// Snapshot de undo del HUD con la sesión de dibujo propia del motor.
        pub(crate) type PlayerUiHudUndoSnapshot =
            $crate::player_ui::hud_undo::PlayerUiHudUndoSnapshot<$object_draw>;

        impl $state {
            pub(crate) fn capture_player_ui_hud_undo_snapshot_with_key(
                &self,
                key: &str,
            ) -> Option<PlayerUiHudUndoSnapshot> {
                if !self.player_ui_edit_active {
                    return None;
                }
                Some(PlayerUiHudUndoSnapshot {
                    key: key.to_string(),
                    text_boxes: self
                        .player_ui_text_boxes
                        .get(key)
                        .cloned()
                        .unwrap_or_default(),
                    buttons: self.player_ui_buttons.get(key).cloned().unwrap_or_default(),
                    images: self.player_ui_images.get(key).cloned().unwrap_or_default(),
                    objects: self.player_ui_objects.get(key).cloned().unwrap_or_default(),
                    text_inputs: self
                        .player_ui_text_inputs
                        .get(key)
                        .cloned()
                        .unwrap_or_default(),
                    ranges: self.player_ui_ranges.get(key).cloned().unwrap_or_default(),
                    selects: self.player_ui_selects.get(key).cloned().unwrap_or_default(),
                    radios: self.player_ui_radios.get(key).cloned().unwrap_or_default(),
                    life_bars: self.player_ui_life_bars.get(key).cloned().unwrap_or_default(),
                    object_draw: self.player_ui_object_draw.clone(),
                    text_next_id: self.player_ui_text_next_id,
                    selected_text_id: self.player_ui_selected_text_id,
                    selected_button_id: self.player_ui_selected_button_id,
                    selected_image_id: self.player_ui_selected_image_id,
                    selected_object_id: self.player_ui_selected_object_id,
                    selected_text_input_id: self.player_ui_selected_text_input_id,
                    selected_range_id: self.player_ui_selected_range_id,
                    selected_select_id: self.player_ui_selected_select_id,
                    selected_radio_id: self.player_ui_selected_radio_id,
                    selected_life_bar_id: self.player_ui_selected_life_bar_id,
                    marked_elements: self.player_ui_marked_elements.clone(),
                    text_editing_id: self.player_ui_text_editing_id,
                })
            }

            /// Registra el estado actual del HUD antes de una mutación (Ctrl+Z).
            pub(crate) fn push_undo_player_ui_hud(&mut self) {
                if self.is_applying_undo || !self.player_ui_edit_active {
                    return;
                }
                let Some(key) = self.player_ui_screen_key() else {
                    return;
                };
                let Some(snapshot) = self.capture_player_ui_hud_undo_snapshot_with_key(&key) else {
                    return;
                };
                self.redo_stack.clear();
                self.undo_stack
                    .push($undo_action::RestorePlayerUiHud { snapshot: Box::new(snapshot) });
                $( self.$on_push(); )?
            }

            pub(crate) fn restore_player_ui_hud_undo_snapshot(
                &mut self,
                snap: PlayerUiHudUndoSnapshot,
            ) {
                let key = snap.key.clone();
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_text_boxes,
                    &key,
                    snap.text_boxes,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_buttons,
                    &key,
                    snap.buttons,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_images,
                    &key,
                    snap.images,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_objects,
                    &key,
                    snap.objects,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_text_inputs,
                    &key,
                    snap.text_inputs,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_ranges,
                    &key,
                    snap.ranges,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_selects,
                    &key,
                    snap.selects,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_radios,
                    &key,
                    snap.radios,
                );
                $crate::player_ui::hud_undo::restore_hud_vec(
                    &mut self.player_ui_life_bars,
                    &key,
                    snap.life_bars,
                );

                self.player_ui_object_draw = snap.object_draw;
                self.player_ui_text_next_id = snap.text_next_id;
                self.player_ui_selected_text_id = snap.selected_text_id;
                self.player_ui_selected_button_id = snap.selected_button_id;
                self.player_ui_selected_image_id = snap.selected_image_id;
                self.player_ui_selected_object_id = snap.selected_object_id;
                self.player_ui_selected_text_input_id = snap.selected_text_input_id;
                self.player_ui_selected_range_id = snap.selected_range_id;
                self.player_ui_selected_select_id = snap.selected_select_id;
                self.player_ui_selected_radio_id = snap.selected_radio_id;
                self.player_ui_selected_life_bar_id = snap.selected_life_bar_id;
                self.player_ui_marked_elements = snap.marked_elements;
                self.player_ui_text_editing_id = snap.text_editing_id;
                self.player_ui_text_drag = None;
                self.player_ui_last_text_click = None;

                self.rebuild_player_ui_overlay();
                self.rebuild_player_ui_object_draw_overlay();
                self.emit_player_ui_text_boxes_list();
            }
        }
    };
}
