//! Catálogo de pantallas Player UI y pantalla activa en play, compartido entre motores.

use std::collections::HashMap;

use crate::ipc::PlayerUiScreenInfo;

use super::config::{
    PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiTextBox,
};

/// ¿Coinciden el catálogo recibido y el nombre de cada pantalla?
pub fn screens_catalog_matches(
    screens: &[PlayerUiScreenInfo],
    names: &HashMap<String, String>,
) -> bool {
    if screens.len() != names.len() {
        return false;
    }
    screens
        .iter()
        .all(|s| names.get(&s.id).is_some_and(|name| name == &s.name))
}

/// ¿Tiene la pantalla algún elemento HUD?
pub fn screen_has_hud_content(
    key: &str,
    text_boxes: &HashMap<String, Vec<PlayerUiTextBox>>,
    buttons: &HashMap<String, Vec<PlayerUiButton>>,
    images: &HashMap<String, Vec<PlayerUiImage>>,
    objects: &HashMap<String, Vec<PlayerUiObject>>,
    life_bars: &HashMap<String, Vec<PlayerUiLifeBar>>,
) -> bool {
    text_boxes.get(key).is_some_and(|v| !v.is_empty())
        || buttons.get(key).is_some_and(|v| !v.is_empty())
        || images.get(key).is_some_and(|v| !v.is_empty())
        || objects.get(key).is_some_and(|v| !v.is_empty())
        || life_bars.get(key).is_some_and(|v| !v.is_empty())
}

/// Genera en el motor el `impl State` del catálogo de pantallas.
///
/// `$ipc` es el módulo IPC del motor (sus `EngineEvent` y `send_event` son propios).
#[macro_export]
macro_rules! player_ui_screens_impl {
    ($state:ty, $ipc:ident $(,)?) => {
        impl $state {
            fn player_ui_player_screen_names_match(
                &self,
                screens: &[$crate::ipc::PlayerUiScreenInfo],
            ) -> bool {
                $crate::player_ui::screens::screens_catalog_matches(
                    screens,
                    &self.player_ui_player_screen_names,
                )
            }

            pub(crate) fn sync_player_ui_screens(
                &mut self,
                screens: &[$crate::ipc::PlayerUiScreenInfo],
            ) {
                if self.player_ui_player_screen_names_match(screens) {
                    return;
                }
                self.player_ui_player_screen_names.clear();
                for s in screens {
                    self.player_ui_player_screen_names
                        .insert(s.id.clone(), s.name.clone());
                }
            }

            pub(crate) fn player_ui_play_screen_id(&self) -> Option<String> {
                let id = self.player_ui_active_player_screen_id.as_ref()?;
                let key = format!("player:{id}");
                if self.player_ui_screen_has_hud_content(&key) {
                    Some(id.clone())
                } else {
                    None
                }
            }

            fn player_ui_screen_has_hud_content(&self, key: &str) -> bool {
                $crate::player_ui::screens::screen_has_hud_content(
                    key,
                    &self.player_ui_text_boxes,
                    &self.player_ui_buttons,
                    &self.player_ui_images,
                    &self.player_ui_objects,
                    &self.player_ui_life_bars,
                )
            }
        }
    };
}
