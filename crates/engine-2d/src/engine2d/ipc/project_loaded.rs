use rai_engine_core::ipc::{
    ControlBindingsData, EntityRestoreAnimation, EntityRestorePhysics, EntityRestoreScript,
    EntityRestoreTransform, PlayerUiScreenInfo,
};
use serde::{Deserialize, Serialize};

use super::events::HudImageInfo;
use super::snapshots::SaveUiScreenSnapshot;

// ---------------------------------------------------------------------------
// Tipos y eventos exclusivos del motor 2D (comandos comunes -> core/src/ipc)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded2dSceneTab {
    pub id: u32,
    pub name: String,
}

/// Cámara en `project_loaded_2d`.
#[allow(non_snake_case)]
#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded2dCamera2d {
    pub x: f32,
    pub y: f32,
    pub halfH: f32,
}

/// Mundo en `project_loaded_2d`.
#[allow(non_snake_case)]
#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded2dWorld {
    pub worldWidth: f32,
    pub worldHeight: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worldDepth: Option<f32>,
    pub gridVisible: bool,
    pub gridCellSize: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gravity: Option<f32>,
    pub targetFps: f64,
}

/// Evento `project_loaded_2d` (fuera de `EngineEvent` para no heredar snake_case del enum).
#[allow(non_snake_case)]
#[derive(Debug, Serialize)]
pub struct ProjectLoaded2dEvent {
    pub event: &'static str,
    pub activeSceneId: u32,
    pub sceneName: String,
    pub entityCount: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<ProjectLoaded2dSceneTab>,
    pub activeLanguage: String,
    pub formattingLocale: String,
    pub sprites: Vec<ImportSceneSprite>,
    pub sounds: Vec<ImportSceneSprite>,
    pub fonts: Vec<ImportSceneSprite>,
    pub backgrounds: Vec<ImportSceneSprite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hudImages: Vec<HudImageInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub playerUiScreens: Vec<PlayerUiScreenInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menuUiScreens: Vec<SaveUiScreenSnapshot>,
    pub blueprints: serde_json::Value,
    pub world: ProjectLoaded2dWorld,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backgroundPath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera2d: Option<ProjectLoaded2dCamera2d>,
}

#[derive(Debug, Deserialize)]
pub struct ImportSceneWorld {
    pub world_width: f32,
    pub world_height: f32,
    #[serde(default)]
    pub grid_visible: bool,
    pub grid_cell_size: f32,
    #[serde(default)]
    pub gravity: Option<f32>,
    pub target_fps: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ImportSceneCamera2d {
    pub x: f32,
    pub y: f32,
    pub half_h: f32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ImportSceneSprite {
    /// Resource id; `None` only for a sender that has not assigned one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub path: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct ImportSceneEntity {
    pub id: u32,
    pub kind: String,
    pub path: String,
    #[serde(default)]
    pub name: Option<String>,
    pub transform: EntityRestoreTransform,
    #[serde(default)]
    pub physics: Option<EntityRestorePhysics>,
    #[serde(default)]
    pub animations: Option<Vec<EntityRestoreAnimation>>,
    #[serde(default)]
    pub scripts: Option<Vec<EntityRestoreScript>>,
    #[serde(default)]
    pub control_bindings: Option<ControlBindingsData>,
    #[serde(default)]
    pub points: Option<[[f32; 2]; 4]>,
    #[serde(default)]
    pub omit_scale: bool,
    #[serde(default)]
    pub skip_transform: bool,
    #[serde(default)]
    pub apply_initial_animation_frame: Option<bool>,
    #[serde(default)]
    pub projectile: Option<crate::engine2d::config_2d::projectiles::ProjectileConfig>,
    /// Dureza de gameplay (0 = proyectiles la ignoran).
    #[serde(default)]
    pub hardness: u32,
    /// Marks this entity as the scene's real player (same contract as 3D).
    #[serde(default)]
    pub is_player: bool,
}

#[derive(Debug, Deserialize)]
pub struct ImportScenePayload {
    #[serde(default = "default_import_scene_name")]
    pub scene: String,
    pub world: ImportSceneWorld,
    #[serde(default)]
    pub background_path: Option<String>,
    #[serde(default)]
    pub camera2d: Option<ImportSceneCamera2d>,
    #[serde(default)]
    pub sprites: Vec<ImportSceneSprite>,
    pub entities: Vec<ImportSceneEntity>,
}

fn default_import_scene_name() -> String {
    "2D".to_string()
}

/// Datos de transformación de una entidad para eventos de multiselección
#[derive(Debug, Serialize, Clone)]
pub struct EntityTransformUpdate {
    pub id: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 4], // quaternion xyzw
    pub scale: [f32; 3],
}
