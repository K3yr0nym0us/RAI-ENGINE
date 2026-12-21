use std::collections::HashMap;

use rai_engine_core::i18n::I18nConfig;
use serde::{Deserialize, Serialize};

use crate::engine2d::ipc::{
    SavePlayerUiButtonSnapshot, SavePlayerUiImageSnapshot, SavePlayerUiLifeBarSnapshot,
    SavePlayerUiObjectSnapshot, SavePlayerUiRadioGroupSnapshot, SavePlayerUiRangeSnapshot,
    SavePlayerUiSelectSnapshot, SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot,
    SaveUiScreenSnapshot,
};

pub(super) const SCRIPT_FILE_PREFIX: &str = "@file:";
pub(super) const DEFAULT_CAMERA_2D_HALF_H: f32 = 3.5;

pub(super) const ENTITY_MARKERS: &[&str] = &[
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
pub(super) struct ProjectSaveData {
    #[serde(default)]
    pub(super) r#type: String,
    pub(super) gameStyle: String,
    #[serde(default)]
    pub(super) activeSceneId: Option<u32>,
    #[serde(default)]
    pub(super) world: Option<SavedWorldConfig>,
    #[serde(default)]
    pub(super) backgroundPath: Option<String>,
    #[serde(default)]
    pub(super) entities: Vec<SavedEntity>,
    #[serde(default)]
    pub(super) camera2d: Option<SavedCamera2d>,
    #[serde(default)]
    pub(super) sprites: Vec<NamedPath>,
    #[serde(default)]
    pub(super) sounds: Vec<NamedPath>,
    #[serde(default)]
    pub(super) fonts: Vec<NamedPath>,
    #[serde(default)]
    pub(super) backgrounds: Vec<NamedPath>,
    #[serde(default)]
    pub(super) scenes: Vec<SavedScene>,
    #[serde(default)]
    pub(super) blueprints: Vec<SavedBlueprint>,
    #[serde(default)]
    pub(super) i18n: I18nConfig,
    #[serde(default)]
    pub(super) playerUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default)]
    pub(super) menuUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default, rename = "playerUiTextBoxes")]
    pub(super) player_ui_text_boxes: Vec<SavePlayerUiTextBoxSnapshot>,
    #[serde(default, rename = "playerUiButtons")]
    pub(super) player_ui_buttons: Vec<SavePlayerUiButtonSnapshot>,
    #[serde(default, rename = "playerUiImages")]
    pub(super) player_ui_images: Vec<SavePlayerUiImageSnapshot>,
    #[serde(default, rename = "playerUiObjects")]
    pub(super) player_ui_objects: Vec<SavePlayerUiObjectSnapshot>,
    #[serde(default, rename = "playerUiTextInputs")]
    pub(super) player_ui_text_inputs: Vec<SavePlayerUiTextInputSnapshot>,
    #[serde(default, rename = "playerUiRanges")]
    pub(super) player_ui_ranges: Vec<SavePlayerUiRangeSnapshot>,
    #[serde(default, rename = "playerUiSelects")]
    pub(super) player_ui_selects: Vec<SavePlayerUiSelectSnapshot>,
    #[serde(default, rename = "playerUiRadios")]
    pub(super) player_ui_radios: Vec<SavePlayerUiRadioGroupSnapshot>,
    #[serde(default, rename = "playerUiLifeBars")]
    pub(super) player_ui_life_bars: Vec<SavePlayerUiLifeBarSnapshot>,
    #[serde(default, rename = "hudImages")]
    pub(super) hud_images: Vec<NamedPath>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone)]
pub(super) struct SavedWorldConfig {
    pub(super) worldWidth: f32,
    pub(super) worldHeight: f32,
    #[serde(default)]
    pub(super) worldDepth: Option<f32>,
    #[serde(default)]
    pub(super) gridVisible: bool,
    pub(super) gridCellSize: f32,
    #[serde(default)]
    pub(super) gravity: Option<f32>,
    pub(super) targetFps: f64,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone)]
pub(super) struct SavedCamera2d {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) halfH: f32,
}

#[derive(Debug, Deserialize, Clone)]
pub(super) struct NamedPath {
    pub(super) name: String,
    pub(super) path: String,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone)]
pub(super) struct SavedScene {
    pub(super) id: u32,
    #[serde(default)]
    pub(super) name: String,
    pub(super) world: SavedWorldConfig,
    #[serde(default)]
    pub(super) backgroundPath: Option<String>,
    #[serde(default)]
    pub(super) entities: Vec<SavedEntity>,
    #[serde(default)]
    pub(super) camera2d: Option<SavedCamera2d>,
    #[serde(default)]
    pub(super) sprites: Vec<NamedPath>,
}

#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone)]
pub(super) struct SavedEntity {
    pub(super) id: u32,
    #[serde(default)]
    pub(super) name: Option<String>,
    pub(super) path: String,
    pub(super) kind: String,
    pub(super) position: [f32; 3],
    #[serde(default)]
    pub(super) rotation: Option<[f32; 4]>,
    pub(super) scale: [f32; 3],
    #[serde(default)]
    pub(super) physics_enabled: Option<bool>,
    #[serde(default)]
    pub(super) physics_type: Option<String>,
    #[serde(default)]
    pub(super) points: Option<[[f32; 2]; 4]>,
    #[serde(default)]
    pub(super) animations: Option<Vec<SavedAnimation>>,
    #[serde(default)]
    pub(super) scripts: Option<Vec<SavedScript>>,
    #[serde(default)]
    pub(super) control_bindings: Option<SavedControlBindings>,
    #[serde(default)]
    pub(super) blueprint_id: Option<String>,
    #[serde(default)]
    pub(super) projectile: Option<crate::engine2d::config_2d::projectiles::ProjectileConfig>,
    /// Dureza de gameplay (0 = proyectiles la ignoran).
    #[serde(default)]
    pub(super) hardness: u32,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(super) struct SavedAnimation {
    pub(super) name: String,
    pub(super) fps: u32,
    pub(super) r#loop: bool,
    #[serde(default)]
    pub(super) is_default: Option<bool>,
    #[serde(default)]
    pub(super) facing_right: Option<bool>,
    pub(super) logical_w: u32,
    pub(super) logical_h: u32,
    #[serde(default)]
    pub(super) audio_path: Option<String>,
    pub(super) frames: Vec<SavedAnimationFrame>,
    #[serde(default)]
    pub(super) scripts: Option<Vec<SavedScript>>,
    #[serde(default)]
    pub(super) is_cancelable: Option<bool>,
    #[serde(default)]
    pub(super) selection_mode: Option<String>,
    #[serde(default)]
    pub(super) grid_size: Option<u32>,
    #[serde(default)]
    pub(super) cell_offset_x: Option<u32>,
    #[serde(default)]
    pub(super) cell_offset_y: Option<u32>,
    #[serde(default)]
    pub(super) embedded_in_model: Option<bool>,
    #[serde(default)]
    pub(super) root_motion: Option<bool>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(super) struct SavedAnimationFrame {
    pub(super) path: String,
    pub(super) pivot_x: f32,
    pub(super) pivot_y: f32,
    #[serde(default)]
    pub(super) src_x: Option<u32>,
    #[serde(default)]
    pub(super) src_y: Option<u32>,
    #[serde(default)]
    pub(super) src_w: Option<u32>,
    #[serde(default)]
    pub(super) src_h: Option<u32>,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(super) struct SavedScript {
    pub(super) name: String,
    pub(super) source: String,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub(super) struct SavedControlBindings {
    #[serde(default)]
    pub(super) keyboard_mouse: HashMap<String, SavedScript>,
    #[serde(default)]
    pub(super) gamepad: HashMap<String, SavedScript>,
}

/// `BluePrintEntry` en types.ts.
#[allow(non_snake_case)]
#[derive(Debug, Deserialize, Clone, Serialize)]
pub(super) struct SavedBlueprint {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) category: String,
    pub(super) kind: String,
    pub(super) path: String,
    pub(super) scale: [f32; 3],
    #[serde(default)]
    pub(super) rotation: Option<[f32; 4]>,
    #[serde(default)]
    pub(super) physics_enabled: Option<bool>,
    #[serde(default)]
    pub(super) physics_type: Option<String>,
    #[serde(default)]
    pub(super) animations: Option<Vec<SavedAnimation>>,
    #[serde(default)]
    pub(super) scripts: Option<Vec<SavedScript>>,
    #[serde(default)]
    pub(super) control_bindings: Option<SavedControlBindings>,
    #[serde(default)]
    pub(super) visualModelPath: Option<String>,
    #[serde(default)]
    pub(super) entity_category: Option<String>,
}

#[allow(non_snake_case)]
pub(super) struct ActiveSaveView {
    pub(super) world: SavedWorldConfig,
    pub(super) backgroundPath: Option<String>,
    pub(super) entities: Vec<SavedEntity>,
    pub(super) camera2d: Option<SavedCamera2d>,
    pub(super) sprites: Vec<NamedPath>,
    pub(super) sceneId: u32,
    pub(super) sceneName: String,
}
