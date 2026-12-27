//! HUD Player UI y men� de ejemplo por defecto en plantillas 3D (c�mara play character).

use rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID;
use rai_engine_core::i18n::TextValue;

use crate::engine3d::engine::State;

use super::config::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiButton, PlayerUiObject,
    source_aspect_from_ndc_rect, source_aspect_from_vertices,
};

const MENU_PANEL_ID: u32 = 3;
const MENU_TITLE_ID: u32 = 4;
const MENU_FIRST_ROW_ID: u32 = 5;
/// Primer id libre tras los reservados de la demo (crosshair 1..2, men�
/// demo 3..11): cintur�n e inventario por defecto se asignan desde el
/// asignador global sin reutilizar esos ids.
const FIRST_ID_AFTER_RESERVED_DEMO: u32 = 12;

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

    /// Men� de configuraci�n de ejemplo (pantalla `menu`), editable en el editor.
    ///
    /// Es solo contenido de plantilla: los valores son texto editable y la l�gica
    /// de configuraci�n vive en el script Rhai de escena, no en el motor.
    pub fn seed_default_3d_ui_menu(&mut self) {
        let key = menu_key();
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

        let (objects, buttons) = default_3d_menu_elements();
        let max_id = objects
            .iter()
            .map(|object| object.id)
            .chain(buttons.iter().map(|button| button.id))
            .max()
            .unwrap_or(0);
        self.player_ui_text_next_id = self.player_ui_text_next_id.max(max_id.saturating_add(1));
        self.player_ui_objects
            .entry(key.clone())
            .or_default()
            .extend(objects);
        self.player_ui_buttons
            .entry(key)
            .or_default()
            .extend(buttons);
    }
}

fn menu_key() -> String {
    format!("menu:{DEFAULT_3D_MENU_SCREEN_ID}")
}

/// Panel, t�tulo y filas del men� de ejemplo. Ids reservados tras el crosshair.
fn default_3d_menu_elements() -> (Vec<PlayerUiObject>, Vec<PlayerUiButton>) {
    let panel_vertices = vec![[-0.47, -0.70], [0.47, -0.70], [0.47, 0.78], [-0.47, 0.78]];
    let panel = PlayerUiObject {
        id: MENU_PANEL_ID,
        source_aspect: source_aspect_from_vertices(
            &panel_vertices,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        vertices: panel_vertices,
        fill_color: [0.02, 0.03, 0.05, 0.86],
        texture_path: None,
        z_index: 0,
        locked: false,
        animation: rai_engine_core::player_ui::HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    };

    let title = menu_button(MENU_TITLE_ID, "", "SETTINGS", 0.64, 0.56, 0.13, 20, true);
    let rows = [
        ("vsync", "Vsync: On", 0.44),
        ("shadows", "Shadows: Low / Medium / High", 0.28),
        ("reflections", "Reflections: Off / SSR / RT", 0.12),
        ("textures", "Textures: Low / Medium / High", -0.04),
        ("taa", "TAA: On / Off", -0.20),
        (
            "preset",
            "Preset: TAB cycles Low -> Balanced -> High",
            -0.40,
        ),
        ("hint", "UI Menu demo - every row is editable", -0.58),
    ];
    let mut buttons = Vec::with_capacity(rows.len() + 1);
    buttons.push(title);
    for (index, (key, label, center_y)) in rows.iter().enumerate() {
        let last = index + 1 == rows.len();
        buttons.push(menu_button(
            MENU_FIRST_ROW_ID + index as u32,
            key,
            label,
            *center_y,
            if last { 0.78 } else { 0.76 },
            if last { 0.10 } else { 0.12 },
            10 + index as i32,
            false,
        ));
    }

    (vec![panel], buttons)
}

#[allow(clippy::too_many_arguments)]
fn menu_button(
    id: u32,
    key: &str,
    label: &str,
    center_y: f32,
    width: f32,
    height: f32,
    z_index: i32,
    is_title: bool,
) -> PlayerUiButton {
    let is_hint = id > MENU_FIRST_ROW_ID + 5;
    let transparent = is_title || is_hint;
    PlayerUiButton {
        id,
        key: key.to_string(),
        visible: true,
        script_rhai: String::new(),
        shape_type: "rect".to_string(),
        round: if is_title { 0.0 } else { 4.0 },
        background_color: if transparent {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            [0.09, 0.10, 0.14, 1.0]
        },
        texture_path: None,
        transparency_background: if transparent { 0.0 } else { 0.94 },
        text: TextValue::literal(label),
        text_color: if is_hint {
            [0.68, 0.72, 0.82, 1.0]
        } else {
            [0.96, 0.97, 1.0, 1.0]
        },
        transparency_text: 1.0,
        hover_background_color: None,
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: None,
        font_path: String::new(),
        font_name: String::new(),
        font_size: super::config::DEFAULT_BUTTON_FONT_SIZE,
        padding_x: super::config::DEFAULT_BUTTON_PADDING,
        padding_y: super::config::DEFAULT_BUTTON_PADDING,
        border_color: [0.25, 0.52, 0.92, 1.0],
        border_weight: if transparent { 0.0 } else { 1.4 },
        center_x: 0.0,
        center_y,
        width,
        height,
        source_aspect: source_aspect_from_ndc_rect(
            width,
            height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index,
        locked: false,
        animation: rai_engine_core::player_ui::HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_menu_keeps_editable_setting_rows_with_unique_ids() {
        let (objects, buttons) = default_3d_menu_elements();
        let labels: Vec<&str> = buttons
            .iter()
            .map(|button| button.text.source_text())
            .collect();
        assert_eq!(objects.len(), 1);
        assert!(labels.contains(&"SETTINGS"));
        assert!(labels.iter().any(|label| label.contains("Vsync")));
        assert!(labels.iter().any(|label| label.contains("Shadows")));
        assert!(labels.iter().any(|label| label.contains("Reflections")));

        let mut ids: Vec<u32> = objects
            .iter()
            .map(|object| object.id)
            .chain(buttons.iter().map(|button| button.id))
            .collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }

    #[test]
    fn belt_and_inventory_default_ids_start_after_the_reserved_demo() {
        use rai_engine_core::editor_defaults::player_ui::{
            DEFAULT_CROSSHAIR_H_OBJECT_ID, DEFAULT_CROSSHAIR_V_OBJECT_ID,
        };
        let (objects, buttons) = default_3d_menu_elements();
        let max_reserved = objects
            .iter()
            .map(|object| object.id)
            .chain(buttons.iter().map(|button| button.id))
            .chain([DEFAULT_CROSSHAIR_H_OBJECT_ID, DEFAULT_CROSSHAIR_V_OBJECT_ID])
            .max()
            .unwrap_or(0);
        assert!(FIRST_ID_AFTER_RESERVED_DEMO > max_reserved);
        let (belt_buttons, belt_texts) =
            rai_engine_core::player_ui::belt_hud_elements(FIRST_ID_AFTER_RESERVED_DEMO);
        let belt_ids: Vec<u32> = belt_buttons
            .iter()
            .map(|button| button.id)
            .chain(belt_texts.iter().map(|text| text.id))
            .collect();
        assert!(!belt_ids.is_empty());
        assert!(
            belt_ids
                .iter()
                .all(|id| *id >= FIRST_ID_AFTER_RESERVED_DEMO)
        );
    }
}
