// (HudElementAnimation ahora se serializa dentro de HudElementAnimationFields)
use rai_engine_core::i18n::TextValue;
use serde::{Deserialize, Serialize};

use super::world_snapshots::default_true;

/// Cuadros HUD en manifest / snapshot del motor (`screen_id`, mismo criterio que entidades).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiTextBoxSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub font_path: String,
    pub font_name: String,
    pub text: TextValue,
    /// Color del texto RGBA; siempre presente en los saves (sin default
    /// de rescate).
    pub text_color: [f32; 4],
    /// Tamaño de fuente en px lógicos a 1080p; siempre presente en saves nuevos.
    pub font_size: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    /// Physical width/height ratio (px) preserved across viewports;
    /// always present in saves (no default).
    pub source_aspect: f32,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    /// Animación de entrada/salida del elemento (campos planos: `animation*`
    /// de entrada y `exit_animation*` de salida).
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

/// Botones HUD en manifest / snapshot del motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiButtonSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub role: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub script_rhai: String,
    #[serde(rename = "type")]
    pub shape_type: String,
    pub round: f32,
    pub background_color: [f32; 4],
    #[serde(default)]
    pub texture_path: Option<String>,
    pub transparency_background: f32,
    pub text: TextValue,
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    pub font_path: String,
    pub font_name: String,
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub source_aspect: Option<f32>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    /// Fondo en hover (`None` = sin estado, hereda la base); serializado siempre.
    pub hover_background_color: Option<[f32; 4]>,
    /// Fondo al activar (`None` = sin estado); serializado siempre.
    pub pressed_background_color: Option<[f32; 4]>,
    /// Texto en hover (`None` = sin estado); serializado siempre.
    pub hover_text_color: Option<[f32; 4]>,
    /// Texto al activar (`None` = sin estado); serializado siempre.
    pub pressed_text_color: Option<[f32; 4]>,
    #[serde(default)]
    pub hover_sound: String,
    #[serde(default)]
    pub select_sound: String,
    /// Tamaño de fuente (px a 1080p); siempre presente en el snapshot.
    pub font_size: f32,
    /// Padding horizontal (px de referencia) por lado; siempre presente.
    pub padding_x: f32,
    /// Padding vertical (px de referencia) por lado; siempre presente.
    pub padding_y: f32,
    /// Animación de entrada/salida del elemento (campos planos).
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiTextInputSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub text: TextValue,
    pub placeholder: String,
    pub max_length: u32,
    pub read_only: bool,
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiRangeSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

/// Barra de vida HUD en manifest / snapshot del motor. Solo aspecto y script:
/// la vida es un valor global del proyecto (`playerLife`).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiLifeBarSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub script_rhai: String,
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
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiSelectSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiRadioGroupSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: Option<f32>,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

/// Objetos HUD poligonales en manifest / snapshot del motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiObjectSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub vertices: Vec<[f32; 2]>,
    /// Physical width/height ratio (px) of the vertices' bbox, preserved
    /// across viewports; always present in saves (no default).
    pub source_aspect: f32,
    #[serde(default = "default_object_fill")]
    pub fill_color: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_path: Option<String>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

fn default_object_fill() -> [f32; 4] {
    crate::engine3d::config_3d::player_ui::object::DEFAULT_OBJECT_FILL
}

/// Imágenes HUD en manifest / snapshot del motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SavePlayerUiImageSnapshot {
    pub scope: String,
    pub screen_id: String,
    pub id: u32,
    pub image_path: String,
    pub image_name: String,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}
