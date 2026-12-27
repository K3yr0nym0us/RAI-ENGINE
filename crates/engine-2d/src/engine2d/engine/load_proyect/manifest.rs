use std::collections::HashMap;

use rai_engine_core::i18n::I18nConfig;
use serde::{Deserialize, Serialize};

use crate::engine2d::ipc::{
    SavePlayerUiButtonSnapshot, SavePlayerUiImageSnapshot, SavePlayerUiLifeBarSnapshot,
    SavePlayerUiObjectSnapshot, SavePlayerUiRadioGroupSnapshot, SavePlayerUiRangeSnapshot,
    SavePlayerUiSelectSnapshot, SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot,
    SaveUiScreenSnapshot,
};

pub(in crate::engine2d::engine) const SCRIPT_FILE_PREFIX: &str = "@file:";
pub(in crate::engine2d::engine) const DEFAULT_CAMERA_2D_HALF_H: f32 = 3.5;

pub(in crate::engine2d::engine) const ENTITY_MARKERS: &[&str] = &[
    "[EditorBox]",
    "[Ground]",
    "[Player]",
    "[EditorCamera]",
    "[Sun]",
    "[Colisionador]",
    "[ExecutionArea]",
];

// ── Manifest: nombres de campo = claves JSON en `src/shared-types/types.ts`. ─

#[allow(non_snake_case)]
#[derive(Debug, Deserialize)]
pub(in crate::engine2d::engine) struct ProjectSaveData {
    #[serde(default)]
    pub(in crate::engine2d::engine) r#type: String,
    pub(in crate::engine2d::engine) gameStyle: String,
    #[serde(default)]
    pub(in crate::engine2d::engine) activeSceneId: Option<u32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) world: Option<SavedWorldConfig>,
    #[serde(default)]
    pub(in crate::engine2d::engine) backgroundPath: Option<String>,
    #[serde(default)]
    pub(in crate::engine2d::engine) entities: Vec<SavedEntity>,
    #[serde(default)]
    pub(in crate::engine2d::engine) player: Option<SavedEntity>,
    #[serde(default)]
    pub(in crate::engine2d::engine) camera2d: Option<SavedCamera2d>,
    #[serde(default)]
    pub(in crate::engine2d::engine) sprites: Vec<NamedPath>,
    #[serde(default)]
    pub(in crate::engine2d::engine) sounds: Vec<NamedPath>,
    #[serde(default)]
    pub(in crate::engine2d::engine) fonts: Vec<NamedPath>,
    #[serde(default)]
    pub(in crate::engine2d::engine) backgrounds: Vec<NamedPath>,
    #[serde(default)]
    pub(in crate::engine2d::engine) scenes: Vec<SavedScene>,
    #[serde(default)]
    pub(in crate::engine2d::engine) blueprints: Vec<SavedBlueprint>,
    #[serde(default)]
    pub(in crate::engine2d::engine) i18n: I18nConfig,
    #[serde(default)]
    pub(in crate::engine2d::engine) playerUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default)]
    pub(in crate::engine2d::engine) menuUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default, rename = "playerUiTextBoxes")]
    pub(in crate::engine2d::engine) player_ui_text_boxes: Vec<SavePlayerUiTextBoxSnapshot>,
    #[serde(default, rename = "playerUiButtons")]
    pub(in crate::engine2d::engine) player_ui_buttons: Vec<SavePlayerUiButtonSnapshot>,
    #[serde(default, rename = "playerUiImages")]
    pub(in crate::engine2d::engine) player_ui_images: Vec<SavePlayerUiImageSnapshot>,
    #[serde(default, rename = "playerUiObjects")]
    pub(in crate::engine2d::engine) player_ui_objects: Vec<SavePlayerUiObjectSnapshot>,
    #[serde(default, rename = "playerUiTextInputs")]
    pub(in crate::engine2d::engine) player_ui_text_inputs: Vec<SavePlayerUiTextInputSnapshot>,
    #[serde(default, rename = "playerUiRanges")]
    pub(in crate::engine2d::engine) player_ui_ranges: Vec<SavePlayerUiRangeSnapshot>,
    #[serde(default, rename = "playerUiSelects")]
    pub(in crate::engine2d::engine) player_ui_selects: Vec<SavePlayerUiSelectSnapshot>,
    #[serde(default, rename = "playerUiRadios")]
    pub(in crate::engine2d::engine) player_ui_radios: Vec<SavePlayerUiRadioGroupSnapshot>,
    #[serde(default, rename = "playerUiLifeBars")]
    pub(in crate::engine2d::engine) player_ui_life_bars: Vec<SavePlayerUiLifeBarSnapshot>,
    #[serde(default, rename = "uiSelections")]
    pub(in crate::engine2d::engine) ui_selections:
        Vec<rai_engine_core::player_ui::scope::UiSceneSelection>,
    #[serde(default)]
    pub(in crate::engine2d::engine) beltUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default)]
    pub(in crate::engine2d::engine) lifeUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default, rename = "playerLife")]
    pub(in crate::engine2d::engine) player_life:
        Option<rai_engine_core::player_ui::PlayerLifeSnapshot>,
    #[serde(default, rename = "hudImages")]
    pub(in crate::engine2d::engine) hud_images: Vec<NamedPath>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedWorldConfig {
    pub(in crate::engine2d::engine) worldWidth: f32,
    pub(in crate::engine2d::engine) worldHeight: f32,
    #[serde(default)]
    pub(in crate::engine2d::engine) worldDepth: Option<f32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) gridVisible: bool,
    pub(in crate::engine2d::engine) gridCellSize: f32,
    #[serde(default)]
    pub(in crate::engine2d::engine) gravity: Option<f32>,
    pub(in crate::engine2d::engine) targetFps: f64,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedCamera2d {
    pub(in crate::engine2d::engine) x: f32,
    pub(in crate::engine2d::engine) y: f32,
    pub(in crate::engine2d::engine) halfH: f32,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct NamedPath {
    pub(in crate::engine2d::engine) name: String,
    pub(in crate::engine2d::engine) path: String,
}

fn default_saved_world() -> SavedWorldConfig {
    super::scene_store::build_empty_saved_scene(0, "").world
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedScene {
    pub(in crate::engine2d::engine) id: u32,
    #[serde(default)]
    pub(in crate::engine2d::engine) name: String,
    /// Absent in saves that only mirrored the entities of a non-active scene.
    #[serde(default = "default_saved_world")]
    pub(in crate::engine2d::engine) world: SavedWorldConfig,
    #[serde(default)]
    pub(in crate::engine2d::engine) backgroundPath: Option<String>,
    #[serde(default)]
    pub(in crate::engine2d::engine) entities: Vec<SavedEntity>,
    /// Real player entity (3D-compatible scene contract). Legacy saves may store
    /// the playable character inside `entities`; load promotes it.
    #[serde(default)]
    pub(in crate::engine2d::engine) player: Option<SavedEntity>,
    #[serde(default)]
    pub(in crate::engine2d::engine) camera2d: Option<SavedCamera2d>,
    #[serde(default)]
    pub(in crate::engine2d::engine) sprites: Vec<NamedPath>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedEntity {
    pub(in crate::engine2d::engine) id: u32,
    #[serde(default)]
    pub(in crate::engine2d::engine) name: Option<String>,
    pub(in crate::engine2d::engine) path: String,
    pub(in crate::engine2d::engine) kind: String,
    pub(in crate::engine2d::engine) position: [f32; 3],
    #[serde(default)]
    pub(in crate::engine2d::engine) rotation: Option<[f32; 4]>,
    pub(in crate::engine2d::engine) scale: [f32; 3],
    #[serde(default)]
    pub(in crate::engine2d::engine) physics_enabled: Option<bool>,
    #[serde(default)]
    pub(in crate::engine2d::engine) physics_type: Option<String>,
    #[serde(default)]
    pub(in crate::engine2d::engine) points: Option<[[f32; 2]; 4]>,
    #[serde(default)]
    pub(in crate::engine2d::engine) animations: Option<Vec<SavedAnimation>>,
    #[serde(default)]
    pub(in crate::engine2d::engine) scripts: Option<Vec<SavedScript>>,
    #[serde(default)]
    pub(in crate::engine2d::engine) control_bindings: Option<SavedControlBindings>,
    #[serde(default)]
    pub(in crate::engine2d::engine) blueprint_id: Option<String>,
    #[serde(default)]
    pub(in crate::engine2d::engine) projectile:
        Option<crate::engine2d::config_2d::projectiles::ProjectileConfig>,
    /// Dureza de gameplay (0 = proyectiles la ignoran).
    #[serde(default)]
    pub(in crate::engine2d::engine) hardness: u32,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedAnimation {
    pub(in crate::engine2d::engine) name: String,
    pub(in crate::engine2d::engine) fps: u32,
    pub(in crate::engine2d::engine) r#loop: bool,
    #[serde(default)]
    pub(in crate::engine2d::engine) is_default: Option<bool>,
    #[serde(default)]
    pub(in crate::engine2d::engine) facing_right: Option<bool>,
    pub(in crate::engine2d::engine) logical_w: u32,
    pub(in crate::engine2d::engine) logical_h: u32,
    #[serde(default)]
    pub(in crate::engine2d::engine) audio_path: Option<String>,
    pub(in crate::engine2d::engine) frames: Vec<SavedAnimationFrame>,
    #[serde(default)]
    pub(in crate::engine2d::engine) scripts: Option<Vec<SavedScript>>,
    #[serde(default)]
    pub(in crate::engine2d::engine) is_cancelable: Option<bool>,
    #[serde(default)]
    pub(in crate::engine2d::engine) selection_mode: Option<String>,
    #[serde(default)]
    pub(in crate::engine2d::engine) grid_size: Option<u32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) cell_offset_x: Option<u32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) cell_offset_y: Option<u32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) embedded_in_model: Option<bool>,
    #[serde(default)]
    pub(in crate::engine2d::engine) root_motion: Option<bool>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedAnimationFrame {
    pub(in crate::engine2d::engine) path: String,
    pub(in crate::engine2d::engine) pivot_x: f32,
    pub(in crate::engine2d::engine) pivot_y: f32,
    #[serde(default)]
    pub(in crate::engine2d::engine) src_x: Option<u32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) src_y: Option<u32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) src_w: Option<u32>,
    #[serde(default)]
    pub(in crate::engine2d::engine) src_h: Option<u32>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedScript {
    pub(in crate::engine2d::engine) name: String,
    pub(in crate::engine2d::engine) source: String,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedControlBindings {
    #[serde(default)]
    pub(in crate::engine2d::engine) keyboard_mouse: HashMap<String, SavedScript>,
    #[serde(default)]
    pub(in crate::engine2d::engine) gamepad: HashMap<String, SavedScript>,
}

/// `BluePrintEntry` en types.ts.
#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub(in crate::engine2d::engine) struct SavedBlueprint {
    pub(in crate::engine2d::engine) id: String,
    pub(in crate::engine2d::engine) name: String,
    pub(in crate::engine2d::engine) category: String,
    pub(in crate::engine2d::engine) kind: String,
    pub(in crate::engine2d::engine) path: String,
    pub(in crate::engine2d::engine) scale: [f32; 3],
    #[serde(default)]
    pub(in crate::engine2d::engine) rotation: Option<[f32; 4]>,
    #[serde(default)]
    pub(in crate::engine2d::engine) physics_enabled: Option<bool>,
    #[serde(default)]
    pub(in crate::engine2d::engine) physics_type: Option<String>,
    #[serde(default)]
    pub(in crate::engine2d::engine) animations: Option<Vec<SavedAnimation>>,
    #[serde(default)]
    pub(in crate::engine2d::engine) scripts: Option<Vec<SavedScript>>,
    #[serde(default)]
    pub(in crate::engine2d::engine) control_bindings: Option<SavedControlBindings>,
    #[serde(default)]
    pub(in crate::engine2d::engine) visualModelPath: Option<String>,
    #[serde(default)]
    pub(in crate::engine2d::engine) entity_category: Option<String>,
}

#[allow(non_snake_case)]
pub(in crate::engine2d::engine) struct ActiveSaveView {
    pub(in crate::engine2d::engine) world: SavedWorldConfig,
    pub(in crate::engine2d::engine) backgroundPath: Option<String>,
    pub(in crate::engine2d::engine) entities: Vec<SavedEntity>,
    pub(in crate::engine2d::engine) player: Option<SavedEntity>,
    pub(in crate::engine2d::engine) camera2d: Option<SavedCamera2d>,
    pub(in crate::engine2d::engine) sprites: Vec<NamedPath>,
    pub(in crate::engine2d::engine) sceneId: u32,
    pub(in crate::engine2d::engine) sceneName: String,
}
