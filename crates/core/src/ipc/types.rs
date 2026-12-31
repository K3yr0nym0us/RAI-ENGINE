use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Clone)]
pub struct AnimationFrameData {
    pub path: String,
    #[serde(default)]
    pub pivot_x: Option<f32>,
    #[serde(default)]
    pub pivot_y: Option<f32>,
    #[serde(default)]
    pub src_x: Option<u32>,
    #[serde(default)]
    pub src_y: Option<u32>,
    #[serde(default)]
    pub src_w: Option<u32>,
    #[serde(default)]
    pub src_h: Option<u32>,
}

impl AnimationFrameData {
    pub fn resolved_pivot(&self, fallback_w: u32, fallback_h: u32) -> (f32, f32) {
        if let (Some(x), Some(y)) = (self.pivot_x, self.pivot_y) {
            return (x, y);
        }
        let w = self.src_w.unwrap_or(fallback_w).max(1) as f32;
        let h = self.src_h.unwrap_or(fallback_h).max(1) as f32;
        (w * 0.5, h)
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct AnimScriptData {
    pub id: String,
    /// Display only.
    pub name: String,
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ControlScriptData {
    pub name: String,
    pub source: String,
}

/// A project item: stable id and display-only name.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct ItemDefinition {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ControlBindingsData {
    #[serde(default)]
    pub keyboard_mouse: HashMap<String, ControlScriptData>,
    #[serde(default)]
    pub gamepad: HashMap<String, ControlScriptData>,
}

impl ControlBindingsData {
    /// True when any binding carries a non-empty script source. Mirrors the
    /// engine 3D play-controller check: with no scripted bindings the engine
    /// falls back to raw hardware input (its built-in default controls), so
    /// listings must show those effective defaults instead of the empty
    /// saved bindings.
    pub fn has_scripted_bindings(&self) -> bool {
        self.keyboard_mouse
            .values()
            .chain(self.gamepad.values())
            .any(|script| !script.source.trim().is_empty())
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct EntityRestoreTransform {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Debug, Deserialize, Clone)]
pub struct EntityRestorePhysics {
    pub enabled: bool,
    pub body_type: String,
}

/// Optional interaction setup accepted when creating an entity (same fields as
/// `set_interactable`; omitted fields keep defaults).
#[derive(Debug, Deserialize, Clone, Default, PartialEq)]
pub struct InteractableConfig {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub once: Option<bool>,
    #[serde(default)]
    pub max_distance: Option<f32>,
    #[serde(default)]
    pub tooltip_id: Option<String>,
    #[serde(default)]
    pub tooltip_distance: Option<f32>,
    #[serde(default)]
    pub trigger: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub action_name: Option<String>,
    #[serde(default)]
    pub highlight: Option<bool>,
    #[serde(default)]
    pub highlight_color: Option<[u8; 3]>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct EntityRestoreAnimation {
    /// Stable animation id; renaming keeps it.
    pub id: String,
    /// Display only.
    pub name: String,
    pub frames: Vec<AnimationFrameData>,
    pub fps: u32,
    #[serde(rename = "loop")]
    pub loop_: bool,
    #[serde(default)]
    pub flip_horizontal: bool,
    #[serde(default)]
    pub audio_id: Option<String>,
    #[serde(default)]
    pub scripts: Vec<AnimScriptData>,
    #[serde(default)]
    pub is_cancelable: bool,
    #[serde(default)]
    pub is_default: bool,
    /// El clip mueve al personaje según el hueso raíz (root motion).
    #[serde(default)]
    pub root_motion: bool,
}

#[derive(Debug, Deserialize, Clone)]
pub struct EntityRestoreScript {
    pub id: String,
    /// Display only.
    pub name: String,
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlayerUiScreenInfo {
    pub id: String,
    pub name: String,
    /// Script Rhai controlador de la pantalla (menús).
    #[serde(default)]
    pub script_rhai: String,
    /// Tecla que abre/cierra el menú en play (vacío = solo por script).
    #[serde(default)]
    pub open_key: String,
    #[serde(default)]
    pub open_sound: String,
    #[serde(default)]
    pub back_sound: String,
    /// Owning scene; `None` = shown in every scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<u32>,
}

/// Payload JSON de `add_player_ui_button` (idéntico en 2D y 3D).
#[derive(Debug, Deserialize)]
#[allow(non_snake_case)]
pub struct AddPlayerUiButtonPayload {
    #[serde(rename = "type")]
    pub shape_type: String,
    pub round: f32,
    #[serde(rename = "backgroundColor")]
    pub background_color: String,
    #[serde(rename = "texturePath", default)]
    pub texture_path: Option<String>,
    #[serde(rename = "transparencyBackground")]
    pub transparency_background: f32,
    pub text: String,
    #[serde(rename = "textColor")]
    pub text_color: String,
    #[serde(rename = "transparencyText")]
    pub transparency_text: f32,
    #[serde(rename = "fontPath")]
    pub font_path: String,
    #[serde(rename = "fontName", default)]
    pub font_name: String,
    #[serde(rename = "borderColor")]
    pub border_color: String,
    #[serde(rename = "borderWeight")]
    pub border_weight: f32,
}
