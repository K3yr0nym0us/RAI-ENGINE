//! HUD Player UI y menú de ejemplo por defecto en plantillas 3D (cámara play character).

use rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID;
use rai_engine_core::i18n::TextValue;

use crate::engine3d::engine::State;
use crate::engine3d::ipc::{
    SavePlayerUiButtonSnapshot, SavePlayerUiObjectSnapshot, SaveUiScreenSnapshot,
};

use super::config::{PlayerUiButton, PlayerUiObject};

const MENU_PANEL_ID: u32 = 3;
const MENU_TITLE_ID: u32 = 4;
const MENU_FIRST_ROW_ID: u32 = 5;

impl State {
    /// Pantalla HUD + crosshair si el proyecto 3D aún no tiene Player UI (idempotente).
    pub fn ensure_default_3d_player_ui(&mut self) {
        use rai_engine_core::editor_defaults::player_ui::{
            DEFAULT_3D_PLAYER_UI_SCREEN_ID, DEFAULT_3D_PLAYER_UI_SCREEN_NAME,
            DEFAULT_CROSSHAIR_FILL, DEFAULT_CROSSHAIR_H_OBJECT_ID, DEFAULT_CROSSHAIR_V_OBJECT_ID,
            default_crosshair_horizontal_vertices, default_crosshair_vertical_vertices,
        };

        if !self.player_ui_player_screen_names.is_empty()
            || self
                .player_ui_objects
                .get(&format!("player:{DEFAULT_3D_PLAYER_UI_SCREEN_ID}"))
                .is_some_and(|objects| !objects.is_empty())
        {
            return;
        }

        self.player_ui_player_screen_names.insert(
            DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
            DEFAULT_3D_PLAYER_UI_SCREEN_NAME.to_string(),
        );
        self.player_ui_active_player_screen_id = Some(DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string());

        let key = format!("player:{DEFAULT_3D_PLAYER_UI_SCREEN_ID}");
        let objects = self.player_ui_objects.entry(key).or_default();
        objects.push(PlayerUiObject {
            id: DEFAULT_CROSSHAIR_H_OBJECT_ID,
            vertices: default_crosshair_horizontal_vertices(),
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
        });
        objects.push(PlayerUiObject {
            id: DEFAULT_CROSSHAIR_V_OBJECT_ID,
            vertices: default_crosshair_vertical_vertices(),
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
        });
        self.player_ui_text_next_id = self
            .player_ui_text_next_id
            .max(DEFAULT_CROSSHAIR_V_OBJECT_ID.saturating_add(1));
    }

    /// Menú de configuración de ejemplo (pantalla `menu`), editable en el editor.
    ///
    /// Es solo contenido de plantilla: los valores son texto editable y la lógica
    /// de configuración vive en el script Rhai de escena, no en el motor.
    pub fn ensure_default_3d_ui_menu(&mut self) {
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

/// Panel, título y filas del menú de ejemplo. Ids reservados tras el crosshair.
fn default_3d_menu_elements() -> (Vec<PlayerUiObject>, Vec<PlayerUiButton>) {
    let panel = PlayerUiObject {
        id: MENU_PANEL_ID,
        vertices: vec![[-0.47, -0.70], [0.47, -0.70], [0.47, 0.78], [-0.47, 0.78]],
        fill_color: [0.02, 0.03, 0.05, 0.86],
        texture_path: None,
        z_index: 0,
        locked: false,
        animation: rai_engine_core::player_ui::HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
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
        source_aspect: (width / height.max(0.01)).max(0.01),
        z_index,
        locked: false,
        animation: rai_engine_core::player_ui::HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
    }
}

fn object_snapshot(object: &PlayerUiObject) -> SavePlayerUiObjectSnapshot {
    SavePlayerUiObjectSnapshot {
        scope: "menu".to_string(),
        screen_id: DEFAULT_3D_MENU_SCREEN_ID.to_string(),
        id: object.id,
        vertices: object.vertices.clone(),
        fill_color: object.fill_color,
        texture_path: object.texture_path.clone(),
        z_index: object.z_index,
        locked: object.locked,
        animation: object.animation,
        animation_duration: object.animation_duration,
        animation_delay: object.animation_delay,
        animation_loop: object.animation_loop,
    }
}

fn button_snapshot(button: &PlayerUiButton) -> SavePlayerUiButtonSnapshot {
    SavePlayerUiButtonSnapshot {
        scope: "menu".to_string(),
        screen_id: DEFAULT_3D_MENU_SCREEN_ID.to_string(),
        id: button.id,
        key: button.key.clone(),
        visible: button.visible,
        script_rhai: button.script_rhai.clone(),
        shape_type: button.shape_type.clone(),
        round: button.round,
        background_color: button.background_color,
        texture_path: button.texture_path.clone(),
        transparency_background: button.transparency_background,
        text: button.text.clone(),
        text_color: button.text_color,
        transparency_text: button.transparency_text,
        font_path: button.font_path.clone(),
        font_name: button.font_name.clone(),
        border_color: button.border_color,
        border_weight: button.border_weight,
        center_x: button.center_x,
        center_y: button.center_y,
        width: button.width,
        height: button.height,
        source_aspect: Some(button.source_aspect),
        z_index: button.z_index,
        locked: button.locked,
        animation: button.animation,
        animation_duration: button.animation_duration,
        animation_delay: button.animation_delay,
        animation_loop: button.animation_loop,
        hover_background_color: button.hover_background_color,
        pressed_background_color: button.pressed_background_color,
        hover_text_color: button.hover_text_color,
        pressed_text_color: button.pressed_text_color,
        font_size: button.font_size,
        padding_x: button.padding_x,
        padding_y: button.padding_y,
    }
}

pub fn default_3d_project_ui_screens() -> Vec<SaveUiScreenSnapshot> {
    use rai_engine_core::editor_defaults::player_ui::{
        DEFAULT_3D_PLAYER_UI_SCREEN_ID, DEFAULT_3D_PLAYER_UI_SCREEN_NAME,
    };
    vec![SaveUiScreenSnapshot {
        id: DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
        name: DEFAULT_3D_PLAYER_UI_SCREEN_NAME.to_string(),
        active: true,
        script_rhai: String::new(),
        open_key: String::new(),
    }]
}

pub fn default_3d_project_ui_objects() -> Vec<SavePlayerUiObjectSnapshot> {
    use rai_engine_core::editor_defaults::player_ui::{
        DEFAULT_3D_PLAYER_UI_SCREEN_ID, DEFAULT_CROSSHAIR_FILL, DEFAULT_CROSSHAIR_H_OBJECT_ID,
        DEFAULT_CROSSHAIR_V_OBJECT_ID, default_crosshair_horizontal_vertices,
        default_crosshair_vertical_vertices,
    };
    let mut objects = vec![
        SavePlayerUiObjectSnapshot {
            scope: "player".to_string(),
            screen_id: DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
            id: DEFAULT_CROSSHAIR_H_OBJECT_ID,
            vertices: default_crosshair_horizontal_vertices(),
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
        },
        SavePlayerUiObjectSnapshot {
            scope: "player".to_string(),
            screen_id: DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
            id: DEFAULT_CROSSHAIR_V_OBJECT_ID,
            vertices: default_crosshair_vertical_vertices(),
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
        },
    ];
    let (menu_objects, _) = default_3d_menu_elements();
    objects.extend(menu_objects.iter().map(object_snapshot));
    objects
}

pub fn default_3d_project_ui_buttons() -> Vec<SavePlayerUiButtonSnapshot> {
    let (_, menu_buttons) = default_3d_menu_elements();
    menu_buttons.iter().map(button_snapshot).collect()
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
}
