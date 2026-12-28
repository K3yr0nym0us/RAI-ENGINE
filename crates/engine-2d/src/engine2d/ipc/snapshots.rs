use rai_engine_core::i18n::TextValue;
use rai_engine_core::ipc::ControlBindingsData;
use serde::{Deserialize, Serialize};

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
    #[serde(default, alias = "scriptRhai")]
    pub script_rhai: String,
    #[serde(default, alias = "openKey")]
    pub open_key: String,
    #[serde(default)]
    pub open_sound: String,
    #[serde(default)]
    pub back_sound: String,
    /// Owning scene; `None` = shown in every scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<u32>,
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
    /// Animación de entrada/salida del elemento (campos planos).
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(default)]
    pub hover_sound: String,
    #[serde(default)]
    pub select_sound: String,
    /// Tamaño de fuente (px a 1080p); siempre presente en el snapshot.
    #[serde(alias = "fontSize")]
    pub font_size: f32,
    /// Padding horizontal (px de referencia) por lado; siempre presente.
    pub padding_x: f32,
    /// Padding vertical (px de referencia) por lado; siempre presente.
    pub padding_y: f32,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

fn default_object_fill() -> [f32; 4] {
    crate::engine2d::config_2d::player_ui::object::DEFAULT_OBJECT_FILL
}

pub(super) fn default_true() -> bool {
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveSceneSnapshotPayload {
    pub world: SaveWorldSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_path: Option<String>,
    pub entities: Vec<SaveEntitySnapshot>,
    /// Full player entity (3D-compatible contract). Preferred by the editor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<SaveEntitySnapshot>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_life: Option<rai_engine_core::player_ui::PlayerLifeSnapshot>,
    /// Manifest-shaped content of the non-active editor scenes (export only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_scenes: Vec<serde_json::Value>,
    /// Demo content the editor leaves out of the project.
    #[serde(
        default,
        skip_serializing_if = "rai_engine_core::template_content::TemplateContent::is_empty"
    )]
    pub template_content: rai_engine_core::template_content::TemplateContent,
}
