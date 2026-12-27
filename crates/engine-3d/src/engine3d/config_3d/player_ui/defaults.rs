//! HUD Player UI y men� de ejemplo por defecto en plantillas 3D (c�mara play character).

use rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID;
use rai_engine_core::player_ui::game_menu::default_game_menu;

use crate::engine3d::engine::State;

use super::config::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiObject, source_aspect_from_vertices,
};

/// First id of the game menu, after the crosshair.
const FIRST_MENU_ID: u32 = 3;
/// First free id after the reserved ones (crosshair 1..2 and the game menu).
const FIRST_ID_AFTER_RESERVED_DEMO: u32 = 64;

rai_engine_core::impl_player_ui_default_hud!(State, FIRST_ID_AFTER_RESERVED_DEMO);

impl State {
    /// HUD screen, crosshair, life bar, belt and `Inventory` menu of a new 3D
    /// project. Never called when a saved project or a scene is loaded.
    pub fn seed_default_3d_player_ui(&mut self) {
        use rai_engine_core::editor_defaults::player_ui::{
            DEFAULT_3D_PLAYER_UI_SCREEN_ID, DEFAULT_3D_PLAYER_UI_SCREEN_NAME,
            DEFAULT_CROSSHAIR_FILL, DEFAULT_CROSSHAIR_H_OBJECT_ID, DEFAULT_CROSSHAIR_V_OBJECT_ID,
            default_crosshair_horizontal_vertices, default_crosshair_vertical_vertices,
        };

        let key = format!("player:{DEFAULT_3D_PLAYER_UI_SCREEN_ID}");
        if !self.player_ui_player_screen_names.is_empty() {
            self.ui_scopes.current.hud = self.player_ui_active_player_screen_id.clone();
            return;
        }
        self.player_ui_player_screen_names.insert(
            DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
            DEFAULT_3D_PLAYER_UI_SCREEN_NAME.to_string(),
        );
        self.player_ui_active_player_screen_id = Some(DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string());

        let crosshair_h_vertices = default_crosshair_horizontal_vertices();
        let crosshair_v_vertices = default_crosshair_vertical_vertices();
        let objects = self.player_ui_objects.entry(key.clone()).or_default();
        objects.push(PlayerUiObject {
            id: DEFAULT_CROSSHAIR_H_OBJECT_ID,
            source_aspect: source_aspect_from_vertices(
                &crosshair_h_vertices,
                HUD_REFERENCE_WIDTH_PX,
                HUD_REFERENCE_HEIGHT_PX,
            ),
            vertices: crosshair_h_vertices,
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        });
        objects.push(PlayerUiObject {
            id: DEFAULT_CROSSHAIR_V_OBJECT_ID,
            source_aspect: source_aspect_from_vertices(
                &crosshair_v_vertices,
                HUD_REFERENCE_WIDTH_PX,
                HUD_REFERENCE_HEIGHT_PX,
            ),
            vertices: crosshair_v_vertices,
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        });
        self.player_ui_text_next_id = self
            .player_ui_text_next_id
            .max(DEFAULT_CROSSHAIR_V_OBJECT_ID.saturating_add(1));
        self.seed_default_overlays();
        self.seed_default_inventory_menu();
    }

    /// The game menu of a new project: ordinary elements the editor restyles,
    /// moves or deletes; the engine supplies their behaviour.
    pub fn seed_default_3d_ui_menu(&mut self) {
        let key = format!("menu:{DEFAULT_3D_MENU_SCREEN_ID}");
        let has_content = self
            .player_ui_text_boxes
            .get(&key)
            .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_buttons
                .get(&key)
                .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_images
                .get(&key)
                .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_objects
                .get(&key)
                .is_some_and(|list| !list.is_empty());
        if has_content {
            return;
        }

        let buttons = default_game_menu(FIRST_MENU_ID, false);
        let next_id = FIRST_MENU_ID.saturating_add(buttons.len() as u32);
        self.player_ui_text_next_id = self.player_ui_text_next_id.max(next_id);
        self.player_ui_buttons.insert(key, buttons);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn belt_and_inventory_default_ids_start_after_the_reserved_menu() {
        let buttons = default_game_menu(FIRST_MENU_ID, false);
        let max_reserved = buttons.iter().map(|button| button.id).max().unwrap_or(0);
        assert!(FIRST_ID_AFTER_RESERVED_DEMO > max_reserved);
    }
}
