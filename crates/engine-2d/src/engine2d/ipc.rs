use std::{
    io::{self, BufRead, Write},
    sync::{OnceLock, mpsc},
    thread,
};

use winit::event_loop::EventLoopProxy;

use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::HudElementAnimation;
use serde::{Deserialize, Serialize};

pub use crate::engine2d::engine_command::{EngineCommand, EngineCommand2dOnly};
pub use rai_engine_core::ipc::{
    AddPlayerUiButtonPayload, AnimScriptData, AnimationFrameData, ControlBindingsData,
    ControlScriptData, EngineCommandCommon, EntityRestoreAnimation, EntityRestorePhysics,
    EntityRestoreScript, EntityRestoreTransform, PlayerUiScreenInfo,
};

// ---------------------------------------------------------------------------
// Tipos y eventos exclusivos del motor 2D (comandos comunes -> core/src/ipc)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded2dSceneTab {
    pub id: u32,
    pub name: String,
}

/// Cámara en `project_loaded_2d` — mismas claves que `types.ts`.
#[allow(non_snake_case)]
#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded2dCamera2d {
    pub x: f32,
    pub y: f32,
    pub halfH: f32,
}

/// Mundo en `project_loaded_2d` — mismas claves que `SavedWorldConfig` en `types.ts`.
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

/// Escribe `project_loaded_2d` en stdout (claves camelCase = `ProjectLoaded2dPayload` en TS).
pub fn send_project_loaded_2d_event(payload: &ProjectLoaded2dEvent) {
    if let Ok(json) = serde_json::to_string(payload) {
        emit_json(&json);
    }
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

// ── Instantánea de guardado (motor → editor) ───────────────────────────────

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveWorldSnapshot {
    pub world_width: f32,
    pub world_height: f32,
    pub world_depth: f32,
    pub grid_visible: bool,
    pub grid_cell_size: f32,
    pub gravity: f32,
    pub target_fps: u64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveScriptSnapshot {
    pub name: String,
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveAnimationFrameSnapshot {
    pub path: String,
    pub pivot_x: f32,
    pub pivot_y: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_x: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_y: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_w: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src_h: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveAnimationSnapshot {
    pub name: String,
    pub fps: u32,
    pub loop_: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facing_right: Option<bool>,
    pub logical_w: u32,
    pub logical_h: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_path: Option<String>,
    pub frames: Vec<SaveAnimationFrameSnapshot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<SaveScriptSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_cancelable: Option<bool>,
    /// Paridad de esquema con el snapshot 3D (root motion solo se usa en 3D).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_motion: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveEntitySnapshot {
    pub id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub kind: String,
    pub path: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<[[f32; 2]; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control_bindings: Option<ControlBindingsData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visual_model_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projectile: Option<crate::engine2d::config_2d::projectiles::ProjectileConfig>,
    /// Dureza de gameplay (0 = proyectiles la ignoran).
    #[serde(default)]
    pub hardness: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerTransformSnapshot {
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    pub frustum_distance: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visual_model_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control_bindings: Option<ControlBindingsData>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveCamera2dSnapshot {
    pub x: f32,
    pub y: f32,
    pub half_h: f32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveAssetRefSnapshot {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveUiScreenSnapshot {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub active: bool,
    /// Habilitada para abrirse en play. Transición: saves sin el campo
    /// cargan como habilitada; al serializar siempre se escribe.
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, alias = "scriptRhai")]
    pub script_rhai: String,
    #[serde(default, alias = "openKey")]
    pub open_key: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiTextBoxSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    #[serde(alias = "fontPath")]
    pub font_path: String,
    #[serde(alias = "fontName")]
    pub font_name: String,
    pub text: TextValue,
    /// Color del texto RGBA; siempre presente en saves nuevos (sin default
    /// de rescate: no hay compatibilidad legacy).
    #[serde(alias = "textColor")]
    pub text_color: [f32; 4],
    /// Tamaño de fuente en px lógicos a 1080p; siempre presente en saves nuevos.
    pub font_size: f32,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    /// Physical width/height ratio (px) preserved across viewports;
    /// always present in new saves (no legacy rescue default).
    #[serde(alias = "sourceAspect")]
    pub source_aspect: f32,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiButtonSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub script_rhai: String,
    #[serde(rename = "type", alias = "shape_type")]
    pub shape_type: String,
    pub round: f32,
    #[serde(alias = "backgroundColor")]
    pub background_color: [f32; 4],
    #[serde(default, alias = "texturePath")]
    pub texture_path: Option<String>,
    #[serde(alias = "transparencyBackground")]
    pub transparency_background: f32,
    pub text: TextValue,
    #[serde(alias = "textColor")]
    pub text_color: [f32; 4],
    #[serde(alias = "transparencyText")]
    pub transparency_text: f32,
    #[serde(alias = "fontPath")]
    pub font_path: String,
    #[serde(alias = "fontName")]
    pub font_name: String,
    #[serde(alias = "borderColor")]
    pub border_color: [f32; 4],
    #[serde(alias = "borderWeight")]
    pub border_weight: f32,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default, alias = "sourceAspect")]
    pub source_aspect: Option<f32>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    /// Fondo en hover (`None` = sin estado, hereda la base); serializado siempre.
    #[serde(alias = "hoverBackgroundColor")]
    pub hover_background_color: Option<[f32; 4]>,
    /// Fondo al activar (`None` = sin estado); serializado siempre.
    #[serde(alias = "pressedBackgroundColor")]
    pub pressed_background_color: Option<[f32; 4]>,
    /// Texto en hover (`None` = sin estado); serializado siempre.
    #[serde(alias = "hoverTextColor")]
    pub hover_text_color: Option<[f32; 4]>,
    /// Texto al activar (`None` = sin estado); serializado siempre.
    #[serde(alias = "pressedTextColor")]
    pub pressed_text_color: Option<[f32; 4]>,
    /// Tamaño de fuente (px a 1080p); siempre presente en el snapshot.
    #[serde(alias = "fontSize")]
    pub font_size: f32,
    /// Padding horizontal (px de referencia) por lado; siempre presente.
    pub padding_x: f32,
    /// Padding vertical (px de referencia) por lado; siempre presente.
    pub padding_y: f32,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiTextInputSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub text: TextValue,
    pub placeholder: String,
    pub max_length: u32,
    pub read_only: bool,
    #[serde(alias = "fontPath")]
    pub font_path: String,
    #[serde(alias = "fontName")]
    pub font_name: String,
    #[serde(alias = "fontSize")]
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(alias = "sourceAspect")]
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiRangeSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(alias = "sourceAspect")]
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
}

/// Barra de vida HUD en manifest / snapshot del motor. Todos los campos
/// siempre presentes en saves nuevos. Única excepción transitoria:
/// `active` lleva `#[serde(default)]` al deserializar para no romper saves
/// anteriores a la barra activa (el ensure marca la activa si ninguna lo
/// está); al serializar siempre se escribe.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiLifeBarSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub script_rhai: String,
    /// Barra activa de su pantalla (ver `PlayerUiLifeBar::active` en core).
    /// `#[serde(default)]` solo al deserializar saves sin el campo (transición).
    #[serde(default)]
    pub active: bool,
    pub max_health: f32,
    pub current_health: f32,
    pub show_text: bool,
    #[serde(alias = "backgroundColor")]
    pub background_color: [f32; 4],
    pub transparency_background: f32,
    #[serde(alias = "fillColor")]
    pub fill_color: [f32; 4],
    pub transparency_fill: f32,
    #[serde(alias = "textColor")]
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    #[serde(alias = "borderColor")]
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub round: f32,
    #[serde(alias = "fontPath")]
    pub font_path: String,
    #[serde(alias = "fontName")]
    pub font_name: String,
    #[serde(alias = "fontSize")]
    pub font_size: f32,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(alias = "sourceAspect")]
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiSelectSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(alias = "fontPath")]
    pub font_path: String,
    #[serde(alias = "fontName")]
    pub font_name: String,
    #[serde(alias = "fontSize")]
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(alias = "sourceAspect")]
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiRadioGroupSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(alias = "fontPath")]
    pub font_path: String,
    #[serde(alias = "fontName")]
    pub font_name: String,
    #[serde(alias = "fontSize")]
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(alias = "sourceAspect")]
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiObjectSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    pub vertices: Vec<[f32; 2]>,
    /// Physical width/height ratio (px) of the vertices' bbox, preserved
    /// across viewports; always present in new saves (no legacy default).
    #[serde(alias = "sourceAspect")]
    pub source_aspect: f32,
    #[serde(alias = "fillColor", default = "default_object_fill")]
    pub fill_color: [f32; 4],
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "texturePath"
    )]
    pub texture_path: Option<String>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

fn default_object_fill() -> [f32; 4] {
    crate::engine2d::config_2d::player_ui::object::DEFAULT_OBJECT_FILL
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiImageSnapshot {
    pub scope: String,
    #[serde(alias = "screenId")]
    pub screen_id: String,
    pub id: u32,
    #[serde(alias = "imagePath")]
    pub image_path: String,
    #[serde(alias = "imageName")]
    pub image_name: String,
    #[serde(alias = "centerX")]
    pub center_x: f32,
    #[serde(alias = "centerY")]
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(alias = "sourceAspect")]
    pub source_aspect: f32,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveSceneSnapshotPayload {
    pub world: SaveWorldSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_path: Option<String>,
    pub entities: Vec<SaveEntitySnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player_transform: Option<SavePlayerTransformSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera2d: Option<SaveCamera2dSnapshot>,
    pub sprites: Vec<SaveAssetRefSnapshot>,
    pub models: Vec<SaveAssetRefSnapshot>,
    pub sounds: Vec<SaveAssetRefSnapshot>,
    pub backgrounds: Vec<SaveAssetRefSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<SaveAssetRefSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hud_images: Vec<SaveAssetRefSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_text_boxes: Vec<SavePlayerUiTextBoxSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_buttons: Vec<SavePlayerUiButtonSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_images: Vec<SavePlayerUiImageSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_ui_objects: Vec<SavePlayerUiObjectSnapshot>,
    pub player_ui_text_inputs: Vec<SavePlayerUiTextInputSnapshot>,
    pub player_ui_ranges: Vec<SavePlayerUiRangeSnapshot>,
    pub player_ui_selects: Vec<SavePlayerUiSelectSnapshot>,
    pub player_ui_radios: Vec<SavePlayerUiRadioGroupSnapshot>,
    pub player_ui_life_bars: Vec<SavePlayerUiLifeBarSnapshot>,
}

// ---------------------------------------------------------------------------
// Eventos que el motor envía al editor (sink in-process) o a stdout sin sink
// ---------------------------------------------------------------------------
#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum EngineEvent {
    Ready {
        gravity: f32,
    },
    Pong,
    /// Idioma de catálogos o locale de formato cambiado en el runtime.
    LocaleChanged {
        #[serde(rename = "activeLanguage")]
        language: String,
        #[serde(rename = "formattingLocale")]
        locale: String,
        epoch: u64,
    },
    Error {
        message: String,
    },
    /// Resultado de evaluar un snippet Rhai desde la consola del editor
    /// (valor de retorno formateado o error de compilación/runtime).
    RhaiSnippetResult {
        source: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Emitido cuando el preview cambia de estado desde el motor.
    PreviewPlayingChanged {
        playing: bool,
    },
    /// Espejo del menú UI del juego abierto/cerrado en play.
    UiMenuChanged {
        open: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        screen_id: Option<String>,
    },
    /// Emitido cuando debe mostrarse/ocultarse el aviso textual de snap 2D.
    SnapHintChanged {
        visible: bool,
    },
    /// Emitido cuando el usuario hace click izquierdo sobre una entidad.
    EntitySelected {
        id: u32,
        name: String,
        position: [f32; 3],
        rotation: [f32; 4], // quaternion xyzw
        scale: [f32; 3],
        physics_enabled: bool,
        physics_type: String,
    },
    /// Emitido cuando el usuario hace click izquierdo en vacío.
    EntityDeselected,
    /// Doble click izquierdo sobre una entidad: abrir propiedades en el editor.
    EntityPropertiesOpen {
        id: u32,
    },
    /// Emitido cuando el cursor pasa por encima de una entidad (solo cuando cambia).
    EntityHovered {
        id: u32,
    },
    /// Emitido cuando el cursor deja de estar sobre cualquier entidad.
    EntityUnhovered,
    /// Emitido cuando un escenario PNG se cargó correctamente.
    ScenarioLoaded {
        id: u32,
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        img_width: u32,
        img_height: u32,
        default_pivot_x: f32,
        default_pivot_y: f32,
    },
    /// Emitido cuando un personaje PNG se cargó correctamente.
    CharacterLoaded {
        id: u32,
        path: String,
        img_width: u32,
        img_height: u32,
        default_pivot_x: f32,
        default_pivot_y: f32,
    },
    /// Emitido cuando una plantilla de proyectil PNG se cargó correctamente.
    ProjectileLoaded {
        id: u32,
        path: String,
        img_width: u32,
        img_height: u32,
        default_pivot_x: f32,
        default_pivot_y: f32,
    },
    /// Emitido al terminar `import_scene` (carga atómica de escena 2D).
    SceneImported {
        entity_count: u32,
    },
    /// Emitido cuando la cámara 2D cambia (fin de pan o zoom).
    #[serde(rename = "camera_2d_updated")]
    Camera2dUpdated {
        x: f32,
        y: f32,
        half_h: f32,
    },
    /// Emitido cuando se cargó una imagen de fondo del mundo.
    BackgroundLoaded {
        path: String,
    },
    /// Emitido mientras el usuario está colocando puntos con una herramienta de dibujo.
    DrawingProgress {
        count: u32,
    },
    /// Emitido cuando se creó un colisionador de 4 puntos.
    ColliderCreated {
        id: u32,
        points: [[f32; 2]; 4],
    },
    /// Emitido cuando se creó un área de ejecución de 4 puntos.
    ExecutionAreaCreated {
        id: u32,
        points: [[f32; 2]; 4],
    },
    /// Emitido cuando una herramienta de dibujo fue cancelada desde el motor.
    ToolCancelled,
    /// Emitido cuando el usuario selecciona el pivot de un frame en modo edición.
    PivotSelected {
        frame_path: String,
        pivot_x: f32,
        pivot_y: f32,
    },
    /// Emitido cuando una animación termina (no loop) o se detiene.
    AnimationFinished {
        entity_id: u32,
    },
    /// Estado de reproducción de animación de una entidad (consulta o tras play/stop).
    #[serde(rename = "entity_animation_play_state")]
    EntityAnimationPlayState {
        entity_id: u32,
        playing: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        loop_: Option<bool>,
    },
    /// Emitido cuando el estado de física de una entidad cambia (activado/desactivado por script).
    PhysicsChanged {
        entity_id: u32,
        enabled: bool,
        body_type: String,
    },
    /// Emitido cuando un sprite PNG se cargó correctamente en el almacén.
    SpriteLoaded {
        path: String,
        name: String,
        width: u32,
        height: u32,
    },
    /// Emitido cuando se eliminó un sprite del almacén.
    SpriteRemoved {
        path: String,
    },
    /// Emitido como respuesta a GetSpritesList: lista de sprites disponibles.
    SpritesList {
        sprites: Vec<SpriteInfo>,
    },
    /// Emitido cuando un archivo de audio se registró en el almacén.
    SoundLoaded {
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó un sonido del almacén.
    SoundRemoved {
        path: String,
    },
    /// Emitido como respuesta a GetSoundsList: lista de sonidos disponibles.
    SoundsList {
        sounds: Vec<SoundInfo>,
    },
    /// Emitido cuando un archivo de fuente se registró en el almacén.
    FontLoaded {
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó una fuente del almacén.
    FontRemoved {
        path: String,
    },
    /// Emitido como respuesta a GetFontsList: lista de fuentes disponibles.
    FontsList {
        fonts: Vec<FontInfo>,
    },
    HudImageLoaded {
        path: String,
        name: String,
        width: u32,
        height: u32,
    },
    HudImageRemoved {
        path: String,
    },
    HudImagesList {
        images: Vec<HudImageInfo>,
    },
    PlayerUiTextBoxAdded {
        id: u32,
        font_path: String,
        font_name: String,
        text: String,
        center_x: f32,
        center_y: f32,
        width: f32,
        height: f32,
    },
    PlayerUiTextBoxUpdated {
        id: u32,
        text: TextValue,
    },
    PlayerUiTextBoxRemoved {
        id: u32,
    },
    PlayerUiTextBoxesList {
        scope: String,
        screen_id: String,
        boxes: Vec<PlayerUiTextBoxListItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        buttons: Vec<PlayerUiButtonListItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<PlayerUiImageListItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        objects: Vec<PlayerUiObjectListItem>,
        text_inputs: Vec<PlayerUiTextInputListItem>,
        ranges: Vec<PlayerUiRangeListItem>,
        selects: Vec<PlayerUiSelectListItem>,
        radios: Vec<PlayerUiRadioGroupListItem>,
        life_bars: Vec<PlayerUiLifeBarListItem>,
    },
    PlayerUiButtonAdded {
        id: u32,
        text: String,
        font_name: String,
    },
    PlayerUiButtonRemoved {
        id: u32,
    },
    PlayerUiImageAdded {
        id: u32,
        image_name: String,
    },
    PlayerUiImageRemoved {
        id: u32,
    },
    PlayerUiObjectAdded {
        id: u32,
        vertex_count: u32,
    },
    PlayerUiObjectRemoved {
        id: u32,
    },
    PlayerUiObjectDrawEnded,
    /// Clic derecho sobre un elemento HUD en edición (abre su mini-modal).
    PlayerUiElementRightClicked {
        element_kind: String,
        id: u32,
    },
    /// La selección única cambió a otro elemento HUD en edición (clic
    /// izquierdo): el editor sigue el foco en su mini-modal si ya está
    /// abierta; nunca la abre por sí solo.
    PlayerUiElementSelected {
        element_kind: String,
        id: u32,
    },
    PlayerUiActiveScreenChanged {
        #[serde(skip_serializing_if = "Option::is_none")]
        screen_id: Option<String>,
    },
    /// Emitido cuando un fondo se registró en el almacén.
    BackgroundAssetLoaded {
        path: String,
        name: String,
    },
    /// Emitido cuando se eliminó un fondo del almacén.
    BackgroundAssetRemoved {
        path: String,
    },
    /// Un recurso no se pudo leer/decodificar (sprite, fuente, imagen HUD).
    AssetLoadFailed {
        kind: String,
        name: String,
        path: String,
        message: String,
    },
    /// Emitido como respuesta a GetBackgroundsList: lista de fondos disponibles.
    BackgroundsList {
        backgrounds: Vec<BackgroundInfo>,
    },
    /// Emitido cuando el cursor se mueve y la herramienta quick_build_place está activa.
    QuickBuildMove {
        x: f32,
        y: f32,
    },
    /// Emitido cuando el usuario hace click con la herramienta quick_build_place activa.
    /// `fit_to_grid` indica si Ctrl estaba presionado al colocar.
    /// `scale` contiene el tamaño final resuelto por el motor para esta colocación.
    QuickBuildClick {
        x: f32,
        y: f32,
        fit_to_grid: bool,
        scale: [f32; 3],
    },
    /// Emitido cuando SetAnimation resolvió/normalizó el tamaño lógico final.
    AnimationLogicalResolved {
        id: u32,
        name: String,
        logical_w: u32,
        logical_h: u32,
    },
    /// Config de proyectil actualizada.
    #[serde(rename = "projectile_config_changed")]
    ProjectileConfigChanged {
        entity_id: u32,
        speed: f32,
        lifetime_s: f32,
        affected_by_gravity: bool,
        gravity_scale: f32,
        align_to_velocity: bool,
        max_bounces: u32,
        bounce_speed_loss: f32,
        hardness: u32,
    },
    /// Impacto de proyectil (`bounced` true = rebote en misma capa Z).
    #[serde(rename = "projectile_hit")]
    ProjectileHit {
        projectile_id: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        hit_entity_id: Option<u32>,
        position: [f32; 3],
        bounced: bool,
    },
    /// Emitido cuando una entidad es eliminada del mundo (por Ctrl+Z, RemoveEntity, etc.).
    /// `kind` permite al frontend sincronizar estado sin inferencias locales.
    EntityRemoved {
        id: u32,
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        points: Option<[[f32; 2]; 4]>,
    },
    /// Emitido cuando el usuario mantiene Ctrl y hace click añadiendo/quitando entidades
    /// a la selección múltiple. `ids` contiene todos los IDs actualmente seleccionados.
    MultiSelectChanged {
        ids: Vec<u32>,
    },
    /// Emitido durante el arrastre en multiselección, contiene todas las transformaciones
    /// actualizadas de las entidades seleccionadas. Permite sincronizar entityTransformsRef
    /// en el frontend para guardar correctamente.
    MultiSelectionTransformed {
        entities: Vec<EntityTransformUpdate>,
    },
    /// Emitido ~1 vez por segundo con métricas de rendimiento del motor.
    DebugMetrics {
        fps: f32,
        frame_time_ms: f32,
        draw_calls: u32,
        physics_bodies: u32,
        cpu_percent: f32,
        #[serde(skip_serializing_if = "Option::is_none")]
        gpu_percent: Option<f32>,
    },
    /// Emitido cuando un actor entra en un área de ejecución (trigger).
    TriggerEntered {
        trigger_id: u32,
        actor_id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        has_attached_script: Option<bool>,
    },
    /// Emitido cuando un actor sale de un área de ejecución (trigger).
    TriggerExited {
        trigger_id: u32,
        actor_id: u32,
    },
    /// Emitido cada 15 minutos cuando el autosave está activo.
    AutosaveTick,
    /// Atlas de sprites 2D sin espacio para empacar la imagen solicitada (una vez por llenado).
    AtlasExhausted {
        atlas_size: u32,
        width: u32,
        height: u32,
    },
    /// Respuesta a `export_save_snapshot`: escena activa lista para el `.save`.
    SaveSnapshotReady {
        scene: Box<SaveSceneSnapshotPayload>,
    },
    /// Respuesta a `get_default_scene_name`.
    DefaultSceneNameReady {
        id: u32,
        name: String,
    },
    /// Progreso humano de `load_proyect` (stdout + panel del editor).
    #[serde(rename = "load_progress")]
    LoadProgress {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        step_ms: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        total_ms: Option<u64>,
    },
}

/// Información básica de un sprite almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SpriteInfo {
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Información básica de un sonido almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SoundInfo {
    pub path: String,
    pub name: String,
}

/// Información básica de una fuente almacenada en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FontInfo {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HudImageInfo {
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiTextBoxListItem {
    pub id: u32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub text: TextValue,
    pub text_color: [f32; 4],
    pub font_size: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiButtonListItem {
    pub id: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub script_rhai: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub text: TextValue,
    #[serde(default)]
    pub shape_type: String,
    #[serde(default)]
    pub round: f32,
    #[serde(default)]
    pub background_color: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub texture_path: Option<String>,
    #[serde(default)]
    pub transparency_background: f32,
    #[serde(default)]
    pub text_color: [f32; 4],
    #[serde(default)]
    pub transparency_text: f32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    #[serde(default)]
    pub border_color: [f32; 4],
    #[serde(default)]
    pub border_weight: f32,
    /// Fondo en hover (`None` = sin estado); serializado siempre.
    pub hover_background_color: Option<[f32; 4]>,
    /// Fondo al activar.
    pub pressed_background_color: Option<[f32; 4]>,
    /// Texto en hover.
    pub hover_text_color: Option<[f32; 4]>,
    /// Texto al activar.
    pub pressed_text_color: Option<[f32; 4]>,
    /// Tamaño de fuente (px a 1080p); siempre presente.
    pub font_size: f32,
    /// Padding horizontal (px de referencia) por lado.
    pub padding_x: f32,
    /// Padding vertical (px de referencia) por lado.
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiTextInputListItem {
    pub id: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub text: TextValue,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub max_length: u32,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiRangeListItem {
    pub id: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiLifeBarListItem {
    pub id: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub script_rhai: String,
    pub active: bool,
    pub max_health: f32,
    pub current_health: f32,
    pub show_text: bool,
    pub background_color: [f32; 4],
    pub transparency_background: f32,
    pub fill_color: [f32; 4],
    pub transparency_fill: f32,
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub round: f32,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiSelectListItem {
    pub id: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiRadioGroupListItem {
    pub id: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    #[serde(default)]
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub z_index: i32,
    pub locked: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiImageListItem {
    pub id: u32,
    pub image_name: String,
    pub z_index: i32,
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiObjectListItem {
    pub id: u32,
    pub vertex_count: u32,
    pub fill_color: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture_path: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub texture_name: String,
    pub z_index: i32,
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation` en core);
    /// siempre presente en snapshots/listas (sin compat legacy).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

/// Información básica de un fondo almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackgroundInfo {
    pub path: String,
    pub name: String,
}

/// Fin de carga 2D desde `extract_dir` (el front sincroniza con snapshot).
pub fn send_project_load_2d_complete_event() {
    if let Ok(json) = serde_json::to_string(&serde_json::json!({
        "event": "project_load_2d_complete",
    })) {
        emit_json(&json);
    }
}

/// Progreso humano de `load_proyect` (stdout + panel del editor).
pub fn send_load_progress(message: &str, step_ms: Option<u64>, total_ms: Option<u64>) {
    send_event(&EngineEvent::LoadProgress {
        message: message.to_string(),
        step_ms,
        total_ms,
    });
}

/// Serializa un evento JSON. Con sink in-process (editor) va por canal;
/// si no, a stdout con flush (motor standalone).
pub fn send_event(event: &EngineEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        emit_json(&json);
    }
}

static EVENT_SINK: OnceLock<mpsc::Sender<String>> = OnceLock::new();

/// Instala el sink de eventos del editor. Solo tiene efecto la primera vez.
pub fn install_event_sink(tx: mpsc::Sender<String>) {
    let _ = EVENT_SINK.set(tx);
}

/// Parsea un comando IPC desde el JSON que construye el editor.
pub fn parse_command(value: &serde_json::Value) -> Option<EngineCommand> {
    serde_json::from_value(value.clone()).ok()
}

/// Entrega una línea JSON al editor si hay sink; si no, la escribe en stdout.
fn emit_json(json: &str) {
    if let Some(sink) = EVENT_SINK.get() {
        let _ = sink.send(json.to_string());
        return;
    }
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    let _ = writeln!(handle, "{json}");
    let _ = handle.flush();
}

/// Lanza un hilo dedicado que lee stdin línea a línea y envía
/// los comandos parseados al event loop del motor vía EventLoopProxy.
/// El proxy despierta el event loop inmediatamente (sin esperar el siguiente frame),
/// lo que elimina la latencia de hasta 16 ms del canal mpsc + WaitUntil.
pub fn start_ipc_thread(proxy: EventLoopProxy<EngineCommand>) {
    thread::Builder::new()
        .name("ipc-stdin".into())
        .spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(line) if !line.trim().is_empty() => {
                        match serde_json::from_str::<EngineCommand>(&line) {
                            Ok(cmd) => {
                                if proxy.send_event(cmd).is_err() {
                                    break; // El event loop cerró el proxy
                                }
                            }
                            Err(e) => eprintln!("[ipc] parse error: {e}"),
                        }
                    }
                    Err(_) => break, // stdin cerrado
                    _ => {}
                }
            }
        })
        .expect("No se pudo crear el hilo IPC");
}

#[cfg(test)]
mod tests {
    use rai_engine_core::i18n::{LocalizedText, TextId, TextValue};
    use serde_json::json;

    use super::{
        EngineEvent, PlayerUiButtonListItem, PlayerUiLifeBarListItem, PlayerUiTextBoxListItem,
        ProjectLoaded2dEvent, ProjectLoaded2dWorld, SavePlayerUiButtonSnapshot,
        SavePlayerUiRangeSnapshot, SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot,
    };

    #[test]
    fn project_loaded_2d_exposes_both_runtime_locales_without_legacy_language() {
        let event = ProjectLoaded2dEvent {
            event: "project_loaded_2d",
            activeSceneId: 1,
            sceneName: "Scene-01".to_owned(),
            entityCount: 0,
            scenes: Vec::new(),
            activeLanguage: "es".to_owned(),
            formattingLocale: "es-MX".to_owned(),
            sprites: Vec::new(),
            sounds: Vec::new(),
            fonts: Vec::new(),
            backgrounds: Vec::new(),
            hudImages: Vec::new(),
            playerUiScreens: Vec::new(),
            menuUiScreens: Vec::new(),
            blueprints: serde_json::json!([]),
            world: ProjectLoaded2dWorld {
                worldWidth: 10.0,
                worldHeight: 10.0,
                worldDepth: None,
                gridVisible: false,
                gridCellSize: 1.0,
                gravity: None,
                targetFps: 0.0,
            },
            backgroundPath: None,
            camera2d: None,
        };

        let value = serde_json::to_value(event).expect("project_loaded_2d must serialize");
        assert_eq!(value["activeLanguage"], "es");
        assert_eq!(value["formattingLocale"], "es-MX");
        assert!(value.get("language").is_none());
    }

    #[test]
    fn preview_state_event_uses_the_editor_protocol_name() {
        let value = serde_json::to_value(EngineEvent::PreviewPlayingChanged { playing: false })
            .expect("PreviewPlayingChanged debe serializar");
        assert_eq!(value["event"], "preview_playing_changed");
        assert_eq!(value["playing"], false);
    }

    #[test]
    fn locale_changed_event_uses_active_and_formatting_locale_names() {
        let value = serde_json::to_value(EngineEvent::LocaleChanged {
            language: "es".to_owned(),
            locale: "es-MX".to_owned(),
            epoch: 7,
        })
        .expect("LocaleChanged debe serializar");

        assert_eq!(
            value,
            json!({
                "event": "locale_changed",
                "activeLanguage": "es",
                "formattingLocale": "es-MX",
                "epoch": 7,
            })
        );
    }

    #[test]
    fn snap_hint_event_uses_the_editor_protocol_name() {
        let value = serde_json::to_value(EngineEvent::SnapHintChanged { visible: true })
            .expect("SnapHintChanged debe serializar");
        assert_eq!(value["event"], "snap_hint_changed");
        assert_eq!(value["visible"], true);
    }

    #[test]
    fn hud_snapshot_text_values_roundtrip_without_legacy_fields() {
        let localized = TextValue::Localized(LocalizedText::new(
            TextId::new("player_ui", "title"),
            "Título",
        ));
        let text_box = SavePlayerUiTextBoxSnapshot {
            scope: "player".into(),
            screen_id: "main".into(),
            id: 1,
            font_path: "fonts/default.ttf".into(),
            font_name: "Default".into(),
            text: localized.clone(),
            text_color: [0.15, 0.25, 0.35, 0.85],
            font_size: 24.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.4,
            height: 0.1,
            source_aspect: 7.111_111,
            z_index: 1,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
        };
        let button = SavePlayerUiButtonSnapshot {
            scope: "player".into(),
            screen_id: "main".into(),
            id: 2,
            key: "play".into(),
            visible: true,
            script_rhai: String::new(),
            shape_type: "rect".into(),
            round: 4.0,
            background_color: [0.0, 0.0, 0.0, 1.0],
            texture_path: None,
            transparency_background: 1.0,
            text: TextValue::literal("Jugar"),
            text_color: [1.0, 1.0, 1.0, 1.0],
            transparency_text: 1.0,
            font_path: "fonts/default.ttf".into(),
            font_name: "Default".into(),
            border_color: [1.0, 1.0, 1.0, 1.0],
            border_weight: 1.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.2,
            height: 0.1,
            source_aspect: Some(2.0),
            z_index: 2,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: Some([1.0, 1.0, 1.0, 1.0]),
            font_size: 36.0,
            padding_x: 16.0,
            padding_y: 10.0,
        };

        let box_json = serde_json::to_value(&text_box).unwrap();
        assert_eq!(box_json["text"], serde_json::to_value(&localized).unwrap());
        // Color/tamaño de la caja: siempre presentes en el snapshot (sin
        // defaults de rescate para proyectos viejos).
        assert_eq!(
            box_json["text_color"],
            serde_json::to_value([0.15f32, 0.25, 0.35, 0.85]).unwrap()
        );
        assert_eq!(box_json["font_size"], 24.0);
        assert!((box_json["source_aspect"].as_f64().unwrap() - 7.111_111).abs() < 1e-4);
        assert!(box_json.get("version").is_none());
        assert!(box_json["text"].get("textKey").is_none());
        let decoded_box: SavePlayerUiTextBoxSnapshot =
            serde_json::from_value(box_json.clone()).unwrap();
        assert_eq!(decoded_box.text, localized);
        assert_eq!(decoded_box.text_color, [0.15, 0.25, 0.35, 0.85]);
        assert_eq!(decoded_box.font_size, 24.0);
        assert_eq!(serde_json::to_value(decoded_box).unwrap(), box_json);

        let button_json = serde_json::to_value(&button).unwrap();
        assert_eq!(
            button_json["text"],
            json!({"kind": "literal", "value": "Jugar"})
        );
        assert!(button_json.get("version").is_none());
        assert!(button_json["text"].get("textKey").is_none());
        // Contrato actual: estados y métricas de fuente siempre presentes
        // (`None` de estado serializa como `null`, nunca se omite la clave).
        assert_eq!(
            button_json["pressed_background_color"],
            serde_json::Value::Null
        );
        assert_eq!(button_json["hover_text_color"], serde_json::Value::Null);
        assert_eq!(button_json["font_size"], 36.0);
        assert_eq!(button_json["padding_x"], 16.0);
        assert_eq!(button_json["padding_y"], 10.0);
        let decoded_button: SavePlayerUiButtonSnapshot =
            serde_json::from_value(button_json.clone()).unwrap();
        assert_eq!(decoded_button.text, TextValue::literal("Jugar"));
        assert_eq!(serde_json::to_value(decoded_button).unwrap(), button_json);
    }

    #[test]
    fn common_snapshot_roundtrip() {
        let input = SavePlayerUiTextInputSnapshot {
            scope: "player".into(),
            screen_id: "main".into(),
            id: 3,
            key: "player_name".into(),
            visible: true,
            text: TextValue::literal("Ana"),
            placeholder: "Name".into(),
            max_length: 12,
            read_only: false,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 28.0,
            padding_x: 8.0,
            padding_y: 8.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: Some(4.0),
            z_index: 3,
            locked: false,
        };
        let value = serde_json::to_value(&input).unwrap();
        let decoded: SavePlayerUiTextInputSnapshot = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), value);

        let range = SavePlayerUiRangeSnapshot {
            scope: "player".into(),
            screen_id: "main".into(),
            id: 4,
            key: "volume".into(),
            visible: true,
            value: 40.0,
            min: 0.0,
            max: 100.0,
            step: 5.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: Some(4.0),
            z_index: 4,
            locked: false,
        };
        let value = serde_json::to_value(&range).unwrap();
        let decoded: SavePlayerUiRangeSnapshot = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), value);
    }

    #[test]
    fn hud_ipc_lists_and_text_updates_serialize_text_values() {
        let localized = TextValue::Localized(LocalizedText::new(
            TextId::new("player_ui", "title"),
            "Título",
        ));
        let event = EngineEvent::PlayerUiTextBoxesList {
            scope: "player".into(),
            screen_id: "main".into(),
            boxes: vec![PlayerUiTextBoxListItem {
                id: 1,
                font_path: "fonts/default.ttf".into(),
                font_name: "Default".into(),
                text: localized.clone(),
                text_color: [0.15, 0.25, 0.35, 0.85],
                font_size: 24.0,
                z_index: 1,
                locked: false,
                animation: rai_engine_core::player_ui::HudElementAnimation::None,
                animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                animation_loop: false,
            }],
            buttons: vec![PlayerUiButtonListItem {
                id: 2,
                key: "play".into(),
                script_rhai: String::new(),
                visible: true,
                text: TextValue::literal("Jugar"),
                shape_type: "rect".into(),
                round: 4.0,
                background_color: [0.09, 0.1, 0.14, 1.0],
                texture_path: None,
                transparency_background: 0.94,
                text_color: [0.96, 0.97, 1.0, 1.0],
                transparency_text: 1.0,
                font_path: "fonts/default.ttf".into(),
                font_name: "Default".into(),
                border_color: [0.25, 0.52, 0.92, 1.0],
                border_weight: 1.4,
                hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
                pressed_background_color: Some([0.5, 0.6, 0.7, 0.8]),
                hover_text_color: None,
                pressed_text_color: None,
                font_size: 36.0,
                padding_x: 16.0,
                padding_y: 16.0,
                z_index: 2,
                locked: false,
                animation: rai_engine_core::player_ui::HudElementAnimation::None,
                animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                animation_loop: false,
            }],
            images: Vec::new(),
            objects: Vec::new(),
            text_inputs: Vec::new(),
            ranges: Vec::new(),
            selects: Vec::new(),
            radios: Vec::new(),
            life_bars: vec![PlayerUiLifeBarListItem {
                id: 3,
                key: "life_3".into(),
                visible: true,
                script_rhai: String::new(),
                active: true,
                max_health: 100.0,
                current_health: 75.0,
                show_text: true,
                background_color: [0.09, 0.1, 0.14, 1.0],
                transparency_background: 1.0,
                fill_color: [0.16, 0.75, 0.35, 1.0],
                transparency_fill: 1.0,
                text_color: [1.0, 1.0, 1.0, 1.0],
                transparency_text: 1.0,
                border_color: [0.25, 0.52, 0.92, 1.0],
                border_weight: 1.4,
                round: 4.0,
                font_path: String::new(),
                font_name: "Default".into(),
                font_size: 30.0,
                z_index: 3,
                locked: false,
            }],
        };
        let value = serde_json::to_value(event).unwrap();
        assert_eq!(
            value["boxes"][0]["text"],
            serde_json::to_value(localized).unwrap()
        );
        assert_eq!(
            value["buttons"][0]["text"],
            json!({"kind": "literal", "value": "Jugar"})
        );
        assert_eq!(value["boxes"][0]["font_path"], "fonts/default.ttf");
        assert_eq!(
            value["boxes"][0]["text_color"],
            serde_json::to_value([0.15f32, 0.25, 0.35, 0.85]).unwrap()
        );
        assert_eq!(value["boxes"][0]["font_size"], 24.0);
        assert_eq!(value["life_bars"][0]["key"], "life_3");
        assert_eq!(value["life_bars"][0]["current_health"], 75.0);
        assert_eq!(value["buttons"][0]["shape_type"], "rect");
        assert_eq!(value["buttons"][0]["round"], 4.0);
        assert_eq!(
            value["buttons"][0]["background_color"],
            serde_json::to_value([0.09f32, 0.1, 0.14, 1.0]).unwrap()
        );
        assert_eq!(
            value["buttons"][0]["transparency_background"],
            serde_json::to_value(0.94f32).unwrap()
        );
        assert_eq!(value["buttons"][0]["font_path"], "fonts/default.ttf");

        let update = serde_json::to_value(EngineEvent::PlayerUiTextBoxUpdated {
            id: 1,
            text: TextValue::literal("Texto editado"),
        })
        .unwrap();
        assert_eq!(
            update["text"],
            json!({"kind": "literal", "value": "Texto editado"})
        );
    }
}
