use rai_engine_core::i18n::TextValue;
// (HudElementAnimation ahora se serializa dentro de HudElementAnimationFields)
use serde::{Deserialize, Serialize};

use super::*;

/// Modo de seguimiento del ojo FPS respecto al jugador en editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayCameraFollowMode {
    /// Reposiciona el ojo hacia la cabeza + offset y recorta con raycast si hay obstáculos.
    FollowCharacter,
    /// Traslada el ojo con el mismo delta que los pies del jugador.
    #[default]
    MoveWithCharacter,
}

// ---------------------------------------------------------------------------
// Tipos y eventos exclusivos del motor 3D (comandos comunes -> core/src/ipc)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveWorldSnapshot {
    pub world_radius: f32,
    pub world_width: f32,
    pub world_height: f32,
    pub world_depth: f32,
    /// Centro XZ de la huella (mundo rectangular descentrado al crecer una cara).
    #[serde(default)]
    pub world_center_x: f32,
    #[serde(default)]
    pub world_center_z: f32,
    pub grid_visible: bool,
    pub grid_cell_size: f32,
    pub gravity: f32,
    pub target_fps: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_ambient: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_intensity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_darkness: Option<f32>,
    /// Ciclo día/noche y posición del sol, para restaurar el `.save` completo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_rise_cardinal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_day: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_night: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_cycle_phase: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphics_texture_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_detail_distance_m: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_tier: Option<String>,
    /// Sistema activo (off/ssr/rt). `None` en saves anteriores a la separación.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_mode: Option<String>,
    /// Tier de RTX. `None` en saves anteriores a la separación.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rt_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_raytracing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection_probes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msaa_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssaa_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taa_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taa_blend: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taa_jitter_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_lod_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_lod1_distance_m: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_lod2_distance_m: Option<f32>,
    /// Partículas GPU-driven (F5): clima + emisores de escena. `None` = sin sección
    /// (escenas viejas); los campos internos van en snake_case tal cual los emite el
    /// motor y el manifiesto del proyecto los copia verbatim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particles: Option<SaveParticlesSnapshot>,
}

/// Sección de partículas del snapshot: un solo emisor de clima opcional + emisores
/// de escena con su configuración editable. Los colores NO viajan: se restauran del
/// preset del material (la UI de F5 no los edita).
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct SaveParticlesSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weather: Option<SaveWeatherSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emitters: Vec<SaveParticleEmitterSnapshot>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SaveWeatherSnapshot {
    /// `rain | snow | fog` (MaterialKind::wire).
    pub kind: String,
    pub intensity: f32,
    /// F6-bis: multiplicador de velocidad de caída (1.0 = preset) y viento horizontal X
    /// (m/s, negativo = hacia la izquierda). `None` en guardados antiguos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fall_speed: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_x: Option<f32>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct SaveParticleEmitterSnapshot {
    /// Id del emisor; la UI usa ids altos (0x6000…) para no chocar con los del motor.
    pub id: u64,
    /// `fire | smoke | fog | rain | snow | sand | water | liquid_cube`.
    pub material: String,
    pub position: [f32; 3],
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub rate: f32,
    #[serde(default)]
    pub max_particles: u32,
    #[serde(default)]
    pub velocity: [f32; 3],
    #[serde(default)]
    pub spread: f32,
    #[serde(default)]
    pub size: f32,
    #[serde(default)]
    pub size_variation: f32,
    #[serde(default)]
    pub life: f32,
    #[serde(default)]
    pub life_variation: f32,
    #[serde(default)]
    pub gravity: f32,
    #[serde(default)]
    pub drag: f32,
    #[serde(default)]
    pub turbulence: f32,
    #[serde(default)]
    pub cohesion: f32,
    #[serde(default)]
    pub ground_y: f32,
    #[serde(default)]
    pub spin: f32,
    #[serde(default)]
    pub wind: [f32; 2],
    #[serde(default)]
    pub billboard: u32,
    #[serde(default = "default_true")]
    pub soft: bool,
    /// Banda (m) del desvanecimiento soft-particle; `None` en guardados
    /// antiguos → al restaurar manda el default del preset del material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub softness: Option<f32>,
    #[serde(default)]
    pub ground_collision: bool,
    #[serde(default)]
    pub accumulate: bool,
    #[serde(default)]
    pub splash: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounciness: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friction: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_end: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stretch: Option<f32>,
    /// Solo `liquid_cube`: tamaño de celda del agua (m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_size: Option<f32>,
    /// Solo `liquid_cube`: color RGB del líquido (0..1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 3]>,
    /// Solo `liquid_cube`: viscosidad (0..1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viscosity: Option<f32>,
}

fn default_true() -> bool {
    true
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
    /// Clip embebido en modelo 3D (sin frames PNG).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded_in_model: Option<bool>,
    /// El clip mueve al personaje según el hueso raíz (root motion).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_motion: Option<bool>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ModelClipInfoEvent {
    pub name: String,
    pub duration_s: f32,
    pub fps: f32,
    /// Root motion activo para este clip en la entidad (para clips
    /// solo-en-origen importados por retarget sale del mapa de la entidad
    /// destino; en los clips propios, del mismo mapa).
    #[serde(default)]
    pub root_motion: bool,
}

/// Asignación de textura embebida por material y nivel gráfico (persistencia `.save`).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveMaterialTextureLod {
    pub material_index: u32,
    #[serde(default)]
    pub tier_image_index: std::collections::HashMap<String, u32>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveEntityTextureLodSnapshot {
    #[serde(default = "default_texture_lod_preview_tier")]
    pub preview_tier: String,
    #[serde(default)]
    pub active_material_index: u32,
    #[serde(default)]
    pub materials: Vec<SaveMaterialTextureLod>,
}

fn default_texture_lod_preview_tier() -> String {
    "low".to_string()
}

/// Un clip transferido por retarget humanoid desde otro modelo. La lista
/// `retarget_clips` acumula todos los envíos de una entidad; las claves
/// singulares `retarget_source_model_id`/`retarget_clip` se conservan con
/// el último envío para compatibilidad con saves de clip único.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetargetClipSource {
    pub clip: String,
    pub source_model_id: String,
}

/// Entidad 3D — docs/yaml/gameplay/Entities_Model_3D.yaml (`common`).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveEntity3DSnapshot {
    pub id: u32,
    pub name: String,
    pub category: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// Fuente de retarget humanoid persistida: clave durable (`model_id` o
    /// ruta normalizada) del modelo cuyos clips se retargetean a esta
    /// entidad. Manifest-safe: todas las claves de retarget son opcionales
    /// (`ausente` = `null`) y se omiten al serializar si están vacías.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retarget_source_model_id: Option<String>,
    /// Clip del último envío desde la fuente (`set_retarget_source`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retarget_clip: Option<String>,
    /// Lista acumulada de clips transferidos por retarget.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retarget_clips: Vec<RetargetClipSource>,
    /// Fuente model-wide conservada cuando convive con una lista acumulada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retarget_model_wide_source_model_id: Option<String>,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics_type: Option<String>,
    pub colision: bool,
    /// Dureza de gameplay (0 = proyectiles la ignoran).
    #[serde(default)]
    pub hardness: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blueprint_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controls: Option<ControlBindingsData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_lod: Option<SaveEntityTextureLodSnapshot>,
    /// Padre de fusión (entidad ancla; esta entidad es el hijo).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "attachParentId"
    )]
    pub attach_parent_id: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "attachLocalPosition"
    )]
    pub attach_local_position: Option<[f32; 3]>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "attachLocalRotation"
    )]
    pub attach_local_rotation: Option<[f32; 4]>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "attachLocalScale"
    )]
    pub attach_local_scale: Option<[f32; 3]>,
    /// Host del socket (esta entidad es hijo enganchado a un socket).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "attachSocketHostId"
    )]
    pub attach_socket_host_id: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "attachSocketName"
    )]
    pub attach_socket_name: Option<String>,
    /// Sockets definidos en esta entidad host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sockets: Vec<crate::engine3d::config_3d::entity_sockets::EntitySocketSnapshot>,
    /// Física secundaria por hueso (jiggle).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bone_physics: Vec<crate::engine3d::config_3d::bone_physics::BonePhysicsSnapshot>,
    /// Config de disparo (solo categoría `projectile`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectile: Option<crate::engine3d::config_3d::projectiles::ProjectileConfig>,
    /// Config de interacción (tooltip/prompt sobre la entidad en play).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interactable: Option<crate::engine3d::ecs::Interactable>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveConfigCameraSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_eye_position: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps_camera_yaw: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps_camera_pitch: Option<f32>,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    pub frustum_distance: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_clip_radius: Option<f32>,
    #[serde(default)]
    pub camera_follow_mode: PlayCameraFollowMode,
    /// Filtros de cámara: siempre presentes en el snapshot.
    #[serde(default)]
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveConfigEditorCameraSnapshot {
    pub position: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 4]>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// `true` si el usuario globalizó el modelo (deja de enrutarse por escena).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global: Option<bool>,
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

/// Cuadros HUD en manifest / snapshot del motor (`screen_id`, mismo criterio que entidades).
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
    /// Animación de entrada/salida del elemento (campos planos: `animation*`
    /// de entrada y `exit_animation*` de salida; compatible con saves previos).
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

/// Botones HUD en manifest / snapshot del motor.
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
    /// Animación de entrada/salida del elemento (campos planos).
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

/// Objetos HUD poligonales en manifest / snapshot del motor.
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
    crate::engine3d::config_3d::player_ui::object::DEFAULT_OBJECT_FILL
}

/// Imágenes HUD en manifest / snapshot del motor.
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
    pub entities: Vec<SaveEntity3DSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<SaveEntity3DSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_camera: Option<SaveConfigCameraSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_editor_camera: Option<SaveConfigEditorCameraSnapshot>,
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
    /// Sección del plugin worldgen (config, reglas de scatter y colocaciones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_gen_3d: Option<serde_json::Value>,
}

// ---------------------------------------------------------------------------
// Eventos que el motor envía al editor (sink in-process) o a stdout sin sink
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Clone)]
pub struct EditorSceneListItem {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub dirty: bool,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlayerUiImageListItem {
    pub id: u32,
    pub image_name: String,
    pub z_index: i32,
    pub locked: bool,
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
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
    #[serde(flatten)]
    pub animations: rai_engine_core::player_ui::HudElementAnimationFields,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HudImageInfo {
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Información básica de un sprite almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SpriteInfo {
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Entrada en `State::model_store` (biblioteca Resources / precarga).
#[derive(Debug, Clone, Default)]
pub struct ModelStoreEntry {
    pub name: String,
    pub category: Option<String>,
    pub model_id: Option<String>,
    pub raiasset_path: Option<String>,
}

/// Información básica de un modelo 3D en el almacén de recursos.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ModelInfo {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Escena dueña del recurso (recursos por escena); `None` = biblioteca global.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<u32>,
    /// `true` si el modelo es global o pertenece a la escena activa. Los selectores
    /// del editor solo ofrecen modelos disponibles en la escena actual.
    pub available_in_scene: bool,
}

/// Pieza de un modelo detectada para dividirlo en variantes independientes.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ModelSplitPart {
    /// Índice de la primitiva en el orden de horneado (`editor_parts`).
    pub index: u32,
    /// Nombre visible (nodo o malla).
    pub name: String,
    /// Nombre del nodo glTF que la contiene.
    pub node: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    pub triangles: u64,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Grupo solicitado al importar un modelo dividido en variantes.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelImportGroup {
    pub name: String,
    #[serde(default)]
    pub category: Option<String>,
    /// Índices de pieza devueltos por `model_split_analysis`.
    pub parts: Vec<u32>,
}

/// Categorías válidas de biblioteca (`ModelCategory` en el renderer).
pub fn normalize_model_library_category(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    match s {
        "character" | "environment" | "object" | "weapon" | "projectile" | "animal"
        | "creature" => Some(s.to_string()),
        _ => None,
    }
}

/// Manifest de blueprint activa en construcción rápida (`docs/yaml/gameplay/Blueprints_Model_3D.yaml`).
#[derive(Debug, Clone, Deserialize)]
pub struct BlueprintPlacementMeta {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub colision: Option<bool>,
    #[serde(default)]
    pub physics_type: Option<String>,
    #[serde(default)]
    pub physics_enabled: Option<bool>,
    #[serde(default)]
    pub rotation: Option<[f32; 4]>,
    #[serde(default)]
    pub scale: Option<[f32; 3]>,
    #[serde(default)]
    pub blueprint_id: Option<String>,
    /// Nombre de plantilla (p. ej. `Environment_04`); no es el nombre de la instancia.
    #[serde(default)]
    pub template_name: Option<String>,
    #[serde(default)]
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    #[serde(default)]
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    /// Clip que debe quedar activo por defecto en la instancia (clips 3D
    /// incrustados en el modelo).
    #[serde(default)]
    pub default_animation: Option<String>,
    /// Clips 3D con root motion activado en la entidad original.
    #[serde(default)]
    pub root_motion_animations: Option<Vec<String>>,
    /// Retarget humanoid heredado de la plantilla: mismo contrato que el
    /// snapshot de entidad (`retarget_*`), aplicado a la instancia al colocar.
    #[serde(default)]
    pub retarget_source_model_id: Option<String>,
    #[serde(default)]
    pub retarget_clip: Option<String>,
    #[serde(default)]
    pub retarget_clips: Vec<RetargetClipSource>,
    #[serde(default)]
    pub retarget_model_wide_source_model_id: Option<String>,
}

fn merge_optional_field<T: Clone>(dst: &mut Option<T>, src: &Option<T>) {
    if dst.is_none() {
        *dst = src.clone();
    }
}

/// Completa categoría/física/scripts desde el registro del motor o la biblioteca de modelos.
pub fn enrich_blueprint_placement_meta(
    blueprint_registry: &std::collections::HashMap<String, BlueprintPlacementMeta>,
    model_store: &std::collections::HashMap<String, ModelStoreEntry>,
    model_path_key: &dyn Fn(&str) -> String,
    meta: &mut BlueprintPlacementMeta,
    preview_path: &str,
) {
    if let Some(id) = meta.blueprint_id.as_deref()
        && let Some(reg) = blueprint_registry.get(id)
    {
        let weak = meta
            .category
            .as_deref()
            .map(|c| c.trim().is_empty() || c == "object")
            .unwrap_or(true);
        if weak && let Some(cat) = reg.category.clone() {
            meta.category = Some(cat);
        }
        merge_optional_field(&mut meta.colision, &reg.colision);
        merge_optional_field(&mut meta.physics_type, &reg.physics_type);
        merge_optional_field(&mut meta.physics_enabled, &reg.physics_enabled);
        merge_optional_field(&mut meta.scale, &reg.scale);
        merge_optional_field(&mut meta.scripts, &reg.scripts);
        merge_optional_field(&mut meta.animations, &reg.animations);
        merge_optional_field(
            &mut meta.retarget_source_model_id,
            &reg.retarget_source_model_id,
        );
        merge_optional_field(&mut meta.retarget_clip, &reg.retarget_clip);
        if meta.retarget_clips.is_empty() {
            meta.retarget_clips = reg.retarget_clips.clone();
        }
        merge_optional_field(
            &mut meta.retarget_model_wide_source_model_id,
            &reg.retarget_model_wide_source_model_id,
        );
        if meta
            .template_name
            .as_deref()
            .map(|n| n.trim().is_empty() || n == "Blueprint")
            .unwrap_or(true)
        {
            merge_optional_field(&mut meta.template_name, &reg.template_name);
        }
    }

    let weak_cat = meta
        .category
        .as_deref()
        .map(|c| c.trim().is_empty() || c == "object")
        .unwrap_or(true);
    if weak_cat {
        let key = model_path_key(preview_path);
        if let Some(entry) = model_store.get(&key)
            && let Some(cat) = normalize_model_library_category(entry.category.as_deref())
        {
            meta.category = Some(cat);
        }
    }
}

/// Categoría para colocar instancias (nombrado incremental + físicas).
pub fn normalize_placement_entity_category(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    match s {
        "environment" | "object" | "character" | "weapon" | "projectile" | "animal"
        | "creature" => Some(s.to_string()),
        "player" => Some("character".to_string()),
        "sun" => Some("sun".to_string()),
        "ground" => Some("ground".to_string()),
        _ => normalize_model_library_category(raw),
    }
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

/// Información básica de un fondo almacenado en el motor.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackgroundInfo {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Default, Serialize, Clone)]
pub struct ImportSceneSprite {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

#[allow(non_snake_case)]
#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded3dSceneTab {
    pub id: u32,
    pub name: String,
}

/// Mundo en `project_loaded_3d` — mismas claves que `SavedWorldConfig` en `types.ts`.
#[allow(non_snake_case)]
#[derive(Debug, Serialize, Clone)]
pub struct ProjectLoaded3dWorld {
    pub worldWidth: f32,
    pub worldHeight: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worldDepth: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worldRadius: Option<f32>,
    /// Centro XZ de la huella (mundo rectangular) por defecto 0.
    #[serde(default)]
    pub worldCenterX: f32,
    #[serde(default)]
    pub worldCenterZ: f32,
    pub gridVisible: bool,
    pub gridCellSize: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gravity: Option<f32>,
    pub targetFps: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lightAmbient: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lightIntensity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadowDarkness: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCycleEnabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunRiseCardinal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCycleDay: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCycleNight: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunCyclePhase: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphicsTextureTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub textureDetailDistance: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflectionTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflectionMode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflectionRaytracing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflectionProbes: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadowTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub msaaTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssaaTier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taaEnabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taaBlend: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taaJitterScale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lodEnabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lod1Distance: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lod2Distance: Option<f32>,
}

/// Evento `project_loaded_3d` (fuera de `EngineEvent` para no heredar snake_case del enum).
#[allow(non_snake_case)]
#[derive(Debug, Serialize)]
pub struct ProjectLoaded3dEvent {
    pub event: &'static str,
    pub activeSceneId: u32,
    pub sceneName: String,
    pub entityCount: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<ProjectLoaded3dSceneTab>,
    pub activeLanguage: String,
    pub formattingLocale: String,
    pub models: Vec<ImportSceneSprite>,
    pub sounds: Vec<ImportSceneSprite>,
    pub fonts: Vec<ImportSceneSprite>,
    pub backgrounds: Vec<ImportSceneSprite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", rename = "hudImages")]
    pub hud_images: Vec<ImportSceneSprite>,
    pub blueprints: serde_json::Value,
    pub world: ProjectLoaded3dWorld,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_camera: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub playerUiScreens: Vec<SaveUiScreenSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menuUiScreens: Vec<SaveUiScreenSnapshot>,
}

#[cfg(test)]
mod tests {
    use rai_engine_core::i18n::{LocalizedText, TextId, TextValue};
    use serde_json::json;

    use super::{
        PlayerUiButtonListItem, PlayerUiTextBoxListItem, ProjectLoaded3dEvent,
        ProjectLoaded3dWorld, SavePlayerUiButtonSnapshot, SavePlayerUiRangeSnapshot,
        SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot,
    };

    fn world() -> ProjectLoaded3dWorld {
        ProjectLoaded3dWorld {
            worldWidth: 10.0,
            worldHeight: 10.0,
            worldDepth: None,
            worldRadius: None,
            worldCenterX: 0.0,
            worldCenterZ: 0.0,
            gridVisible: false,
            gridCellSize: 1.0,
            gravity: None,
            targetFps: 0.0,
            lightAmbient: None,
            lightIntensity: None,
            shadowDarkness: None,
            sunCycleEnabled: None,
            sunRiseCardinal: None,
            sunCycleDay: None,
            sunCycleNight: None,
            sunCyclePhase: None,
            graphicsTextureTier: None,
            textureDetailDistance: None,
            reflectionTier: None,
            reflectionMode: None,
            rtTier: None,
            reflectionRaytracing: None,
            reflectionProbes: None,
            shadowTier: None,
            msaaTier: None,
            ssaaTier: None,
            taaEnabled: None,
            taaBlend: None,
            taaJitterScale: None,
            lodEnabled: None,
            lod1Distance: None,
            lod2Distance: None,
        }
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
            animations: Default::default(),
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
            animations: Default::default(),
        };
        let value = serde_json::to_value(&range).unwrap();
        let decoded: SavePlayerUiRangeSnapshot = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), value);
    }

    #[test]
    fn project_loaded_3d_exposes_both_runtime_locales_without_legacy_language() {
        let event = ProjectLoaded3dEvent {
            event: "project_loaded_3d",
            activeSceneId: 1,
            sceneName: "Scene-01".to_owned(),
            entityCount: 0,
            scenes: Vec::new(),
            activeLanguage: "es".to_owned(),
            formattingLocale: "es-MX".to_owned(),
            models: Vec::new(),
            sounds: Vec::new(),
            fonts: Vec::new(),
            backgrounds: Vec::new(),
            hud_images: Vec::new(),
            blueprints: serde_json::json!([]),
            world: world(),
            player: None,
            config_camera: None,
            playerUiScreens: Vec::new(),
            menuUiScreens: Vec::new(),
        };

        let value = serde_json::to_value(event).expect("project_loaded_3d must serialize");
        assert_eq!(value["activeLanguage"], "es");
        assert_eq!(value["formattingLocale"], "es-MX");
        assert!(value.get("language").is_none());
    }

    #[test]
    fn hud_snapshot_and_list_text_values_roundtrip_without_legacy_fields() {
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
            animations: Default::default(),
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
            animations: Default::default(),
            hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
            pressed_background_color: Some([0.5, 0.6, 0.7, 0.8]),
            hover_text_color: Some([0.9, 0.9, 0.9, 1.0]),
            pressed_text_color: None,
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
        assert_eq!(decoded_box.text, localized.clone());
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
        assert_eq!(button_json["pressed_text_color"], serde_json::Value::Null);
        assert_eq!(button_json["font_size"], 36.0);
        assert_eq!(button_json["padding_x"], 16.0);
        assert_eq!(button_json["padding_y"], 10.0);
        let decoded_button: SavePlayerUiButtonSnapshot =
            serde_json::from_value(button_json.clone()).unwrap();
        assert_eq!(decoded_button.text, TextValue::literal("Jugar"));
        assert_eq!(serde_json::to_value(decoded_button).unwrap(), button_json);

        let box_item = serde_json::to_value(PlayerUiTextBoxListItem {
            id: 1,
            font_path: "fonts/default.ttf".into(),
            font_name: "Default".into(),
            text: localized,
            text_color: [0.15, 0.25, 0.35, 0.85],
            font_size: 24.0,
            z_index: 1,
            locked: false,
            animations: Default::default(),
        })
        .unwrap();
        assert_eq!(
            box_item["text_color"],
            serde_json::to_value([0.15f32, 0.25, 0.35, 0.85]).unwrap()
        );
        assert_eq!(box_item["font_size"], 24.0);
        assert_eq!(
            box_item["text"],
            json!({
                "kind": "localized",
                "id": {"namespace": "player_ui", "key": "title"},
                "source": "Título"
            })
        );
        let button_item = serde_json::to_value(PlayerUiButtonListItem {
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
            pressed_background_color: None,
            hover_text_color: Some([0.9, 0.9, 0.9, 1.0]),
            pressed_text_color: Some([1.0, 1.0, 1.0, 1.0]),
            font_size: 36.0,
            padding_x: 16.0,
            padding_y: 16.0,
            z_index: 2,
            locked: false,
            animations: Default::default(),
        })
        .unwrap();
        assert_eq!(
            button_item["hover_background_color"],
            serde_json::to_value([0.1f32, 0.2, 0.3, 0.4]).unwrap()
        );
        // Sin estado: la clave va siempre, en `null`.
        assert_eq!(
            button_item.get("pressed_background_color"),
            Some(&serde_json::Value::Null)
        );
        assert_eq!(
            button_item["pressed_text_color"],
            serde_json::to_value([1.0f32, 1.0, 1.0, 1.0]).unwrap()
        );
        assert_eq!(
            button_item["text"],
            json!({"kind": "literal", "value": "Jugar"})
        );
        assert_eq!(box_item["font_path"], "fonts/default.ttf");
        assert_eq!(button_item["shape_type"], "rect");
        assert_eq!(button_item["round"], 4.0);
        assert_eq!(
            button_item["background_color"],
            serde_json::to_value([0.09f32, 0.1, 0.14, 1.0]).unwrap()
        );
        assert_eq!(
            button_item["transparency_background"],
            serde_json::to_value(0.94f32).unwrap()
        );
        assert_eq!(button_item["font_path"], "fonts/default.ttf");
    }

    #[test]
    fn hud_snapshot_legacy_animation_loads_as_enter_and_exit_fields_roundtrip_flat() {
        // Save anterior con el campo único `animation` (sin `exit_*`): se
        // carga como animación de ENTRADA y la salida queda en None.
        let legacy = serde_json::from_value::<SavePlayerUiButtonSnapshot>(json!({
            "scope": "player",
            "screen_id": "main",
            "id": 2,
            "key": "play",
            "visible": true,
            "script_rhai": "",
            "type": "rect",
            "round": 4.0,
            "background_color": [0.0, 0.0, 0.0, 1.0],
            "texture_path": null,
            "transparency_background": 1.0,
            "text": {"kind": "literal", "value": "Jugar"},
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 1.0,
            "font_path": "",
            "font_name": "",
            "border_color": [1.0, 1.0, 1.0, 1.0],
            "border_weight": 1.0,
            "center_x": 0.0,
            "center_y": 0.0,
            "width": 0.2,
            "height": 0.1,
            "source_aspect": 2.0,
            "z_index": 2,
            "locked": false,
            "hover_background_color": null,
            "pressed_background_color": null,
            "hover_text_color": null,
            "pressed_text_color": null,
            "font_size": 30.0,
            "padding_x": 12.0,
            "padding_y": 12.0,
            "animation": "slide_in_from_bottom",
            "animation_duration": 1.1,
            "animation_delay": 0.2,
            "animation_loop": false
        }))
        .expect("legacy snapshot without exit fields must load");
        assert_eq!(
            legacy.animations.animation,
            rai_engine_core::player_ui::HudElementAnimation::SlideInFromBottom
        );
        assert_eq!(
            legacy.animations.exit_animation,
            rai_engine_core::player_ui::HudElementAnimation::None
        );

        let mut with_exit = legacy.clone();
        with_exit.animations.exit_animation =
            rai_engine_core::player_ui::HudElementAnimation::FadeOut;
        with_exit.animations.exit_animation_duration = 0.5;
        with_exit.animations.exit_animation_delay = 0.25;
        with_exit.animations.exit_animation_loop = true;
        let value = serde_json::to_value(&with_exit).unwrap();
        // Campos planos: mismo contrato JSON que el editor y los saves.
        assert_eq!(value["animation"], "slide_in_from_bottom");
        assert_eq!(value["exit_animation"], "fade_out");
        assert_eq!(value["exit_animation_duration"], 0.5);
        assert_eq!(value["exit_animation_delay"], 0.25);
        assert_eq!(value["exit_animation_loop"], true);
        let roundtrip: SavePlayerUiButtonSnapshot =
            serde_json::from_value(value).expect("exit fields must roundtrip");
        assert_eq!(roundtrip.animations, with_exit.animations);
    }
}
